//! A thin safe layer over the parts of the DuckDB C API that a job needs.
//!
//! Every handle has an owner whose `Drop` releases it, so no path can leak one.

use std::ffi::{c_char, CStr, CString};
use std::marker::PhantomData;
use std::ptr;

use geox::job::{Capability, Failure, Parameter};
use libduckdb_sys as ffi;
use serde_json::Value;

use crate::fault::{Fault, Outcome};
use crate::functions::{spatial, Function, FUNCTIONS};

/// The bindings describe exactly this version.
pub const DUCKDB_VERSION: &str = "v2.0.1";

/// A count can end at an earlier relation than the full query, so it binds
/// only the prefix of parameters declared by its prepared statement.
pub enum Bindings<'a> {
    All(&'a [Parameter]),
    Prefix(&'a [Parameter]),
}

pub struct Engine {
    connection: Connection,
    // Closed after the connection, because fields drop in order.
    _database: Database,
}

impl Engine {
    /// Opens an empty database in memory that never loads an extension and
    /// never spills to disk, and adds the GeoX functions.
    pub fn open(memory_limit_bytes: u64) -> Outcome<Self> {
        // SAFETY: the function takes nothing and returns a static string.
        let version = unsafe { text(ffi::duckdb_library_version()) };
        if version != DUCKDB_VERSION {
            return Err(Fault::new(
                Failure::Unavailable(Capability::DuckDb),
                format!("the worker needs DuckDB {DUCKDB_VERSION} but found {version}"),
            ));
        }
        // DuckDB would read zero as a limit that no query can meet.
        if memory_limit_bytes == 0 {
            return Err(Fault::engine("the memory limit must not be zero"));
        }
        let database = Database::open(&[
            // The launcher's seccomp policy permits no new tasks.
            ("threads", "1"),
            // One bytewise UTF-8 order for comparisons, GROUP BY and ORDER BY.
            // The job cannot override it once lock_down succeeds.
            ("default_collation", "binary"),
            ("autoinstall_known_extensions", "false"),
            ("autoload_known_extensions", "false"),
            ("allow_community_extensions", "false"),
            ("allow_unsigned_extensions", "false"),
            ("allow_persistent_secrets", "false"),
            ("temp_directory", ""),
            ("memory_limit", &format!("{memory_limit_bytes}B")),
        ])?;
        let engine = Engine {
            connection: Connection::open(&database)?,
            _database: database,
        };
        for function in FUNCTIONS {
            engine.register(function, None)?;
        }
        Ok(engine)
    }

    /// Takes file access, extensions and later settings away for good.
    pub fn lock_down(&self) -> Outcome<()> {
        self.execute("SET disabled_filesystems = 'LocalFileSystem'")?;
        self.execute("SET enable_external_access = false")?;
        self.execute("SET lock_configuration = true")
    }

    /// Runs one statement and drops its result.
    pub fn execute(&self, sql: &str) -> Outcome<()> {
        self.execute_bound(sql, &[])
    }

    /// Executes one statement with a value for each numbered parameter.
    pub fn execute_bound(&self, sql: &str, parameters: &[Parameter]) -> Outcome<()> {
        let statement = Statement::prepare(self, sql)?;
        statement.bind(Bindings::All(parameters))?;
        let mut result = ResultSet::empty();
        // SAFETY: the statement is live and `result` is a valid place for the
        // result, which its owner destroys also after a failure.
        let status = unsafe { ffi::duckdb_execute_prepared(statement.0, &mut result.0) };
        result.check(status)
    }

    /// Starts one SELECT statement. Its rows are computed while they are read.
    pub fn select(&self, sql: &str) -> Outcome<Rows<'_>> {
        self.select_bound(sql, Bindings::All(&[]))
    }

    pub fn select_bound(&self, sql: &str, bindings: Bindings<'_>) -> Outcome<Rows<'_>> {
        let statement = Statement::prepare(self, sql)?;
        // SAFETY: the statement is live.
        let kind = unsafe { ffi::duckdb_prepared_statement_type(statement.0) };
        if kind != ffi::duckdb_statement_type_DUCKDB_STATEMENT_TYPE_SELECT {
            return Err(Fault::engine("a query must be a SELECT statement"));
        }
        statement.bind(bindings)?;
        let mut result = ResultSet::empty();
        // The call is deprecated without a replacement in this C API. It stays
        // because a materialized result would be complete before the row limit
        // could stop it.
        // SAFETY: as in `execute`.
        let status = unsafe { ffi::duckdb_execute_prepared_streaming(statement.0, &mut result.0) };
        result.check(status)?;
        // SAFETY: the result is live, and the column indexes are in range.
        let types = unsafe {
            (0..ffi::duckdb_column_count(&mut result.0))
                .map(|index| ffi::duckdb_column_type(&mut result.0, index))
                .collect()
        };
        Ok(Rows {
            result,
            types,
            _statement: statement,
            _engine: PhantomData,
        })
    }

    pub fn register_polygon(&self) -> Outcome<()> {
        let session = spatial::Session::probe(geox::spatial::Predicate::Within)?;
        self.register(&crate::functions::polygon::POLYGON, Some(session))
    }

    pub fn register_join(&self, query: &geox::job::JoinQuery) -> Outcome<()> {
        self.register(&spatial::MATCHES, Some(spatial::Session::new(query)?))
    }

    fn register(&self, function: &Function, session: Option<spatial::Session>) -> Outcome<()> {
        let name = c_string(function.name)?;
        let capability = if session.is_some() {
            Capability::Geos
        } else if function.name == "geox_wkb_axis" {
            Capability::Parquet
        } else if matches!(
            function.name,
            "geox_planar_distance" | "geox_great_circle_distance"
        ) {
            Capability::Distance
        } else if matches!(function.name, "geox_planar_area" | "geox_spherical_area") {
            Capability::Area
        } else {
            Capability::H3
        };
        // SAFETY: DuckDB copies the name, the types and the function when they
        // are set or registered. The owners release the handles afterward.
        let status = unsafe {
            let handle = ScalarFunction(ffi::duckdb_create_scalar_function());
            ffi::duckdb_scalar_function_set_name(handle.0, name.as_ptr());
            for parameter in function.parameters {
                let parameter = LogicalType(ffi::duckdb_create_logical_type(*parameter));
                ffi::duckdb_scalar_function_add_parameter(handle.0, parameter.0);
            }
            let returns = LogicalType(ffi::duckdb_create_logical_type(function.returns));
            ffi::duckdb_scalar_function_set_return_type(handle.0, returns.0);
            ffi::duckdb_scalar_function_set_function(handle.0, Some(function.callback));
            if let Some(session) = session {
                session.attach(handle.0);
            }
            ffi::duckdb_register_scalar_function(self.connection.0, handle.0)
        };
        if status != ffi::DuckDBSuccess {
            return Err(Fault::new(
                Failure::Unavailable(capability),
                format!("cannot register {}", function.name),
            ));
        }
        Ok(())
    }
}

/// The rows of a running SELECT statement.
pub struct Rows<'a> {
    // Destroyed before the statement, because fields drop in order.
    result: ResultSet,
    types: Vec<ffi::duckdb_type>,
    _statement: Statement,
    _engine: PhantomData<&'a Engine>,
}

impl Rows<'_> {
    pub fn columns(&self) -> usize {
        self.types.len()
    }

    /// Returns the next rows, of which there are at most 2048, or `None` at the
    /// end.
    ///
    /// # Errors
    ///
    /// Fails when the query fails, when a column has a type other than BIGINT,
    /// DOUBLE, BOOLEAN or VARCHAR and when a number is not finite.
    pub fn next_chunk(&mut self) -> Outcome<Option<Vec<Vec<Value>>>> {
        // SAFETY: the result is live, and the owner releases the chunk.
        let chunk = Chunk(unsafe { ffi::duckdb_fetch_chunk(self.result.0) });
        if chunk.0.is_null() {
            // A null chunk marks the end and also an error.
            let error = self.result.error();
            return if error.is_empty() {
                Ok(None)
            } else {
                Err(Fault::from_duckdb(&error))
            };
        }
        // SAFETY: the chunk is live.
        let count = unsafe { ffi::duckdb_data_chunk_get_size(chunk.0) } as usize;
        let mut rows = vec![Vec::with_capacity(self.types.len()); count];
        for (index, kind) in (0..).zip(&self.types) {
            // SAFETY: the chunk is live and has one vector for each type.
            let (vector, validity) = unsafe {
                let vector = ffi::duckdb_data_chunk_get_vector(chunk.0, index);
                (vector, ffi::duckdb_vector_get_validity(vector))
            };
            for (row, values) in rows.iter_mut().enumerate() {
                // SAFETY: a null mask means that every row is valid, and `row`
                // is inside the chunk.
                let valid = validity.is_null()
                    || unsafe { ffi::duckdb_validity_row_is_valid(validity, row as u64) };
                values.push(if valid {
                    // SAFETY: the vector has the type `kind`, and the row is
                    // inside the chunk and not null.
                    unsafe { read_value(vector, *kind, row) }?
                } else {
                    Value::Null
                });
            }
        }
        Ok(Some(rows))
    }
}

/// # Safety
///
/// `vector` must be a live vector of a fetched chunk, which is always flat, and
/// have the type `kind`. The row must be in the chunk and not null.
unsafe fn read_value(
    vector: ffi::duckdb_vector,
    kind: ffi::duckdb_type,
    row: usize,
) -> Outcome<Value> {
    // SAFETY: the caller guarantees the type and the row. DuckDB stores a
    // BOOLEAN as one byte, which is compared and not read as a Rust bool.
    unsafe {
        let data = ffi::duckdb_vector_get_data(vector);
        match kind {
            ffi::DUCKDB_TYPE_DUCKDB_TYPE_BIGINT => Ok((*data.cast::<i64>().add(row)).into()),
            ffi::DUCKDB_TYPE_DUCKDB_TYPE_BOOLEAN => Ok((*data.cast::<u8>().add(row) != 0).into()),
            ffi::DUCKDB_TYPE_DUCKDB_TYPE_DOUBLE => {
                let number = *data.cast::<f64>().add(row);
                serde_json::Number::from_f64(number)
                    .map(Value::Number)
                    .ok_or_else(|| {
                        Fault::engine(format!(
                            "the result holds {number}, which JSON cannot represent"
                        ))
                    })
            }
            ffi::DUCKDB_TYPE_DUCKDB_TYPE_VARCHAR => {
                let string = data.cast::<ffi::duckdb_string_t>().add(row);
                let length = ffi::duckdb_string_t_length(*string) as usize;
                let start = ffi::duckdb_string_t_data(string).cast::<u8>();
                let bytes = if length == 0 {
                    &[]
                } else {
                    std::slice::from_raw_parts(start, length)
                };
                std::str::from_utf8(bytes)
                    .map(Value::from)
                    .map_err(|_| Fault::engine("the result holds text that is not UTF-8"))
            }
            _ => Err(Fault::engine(
                "a result column is not BIGINT, DOUBLE, BOOLEAN or VARCHAR",
            )),
        }
    }
}

struct Database(ffi::duckdb_database);

impl Database {
    fn open(settings: &[(&str, &str)]) -> Outcome<Self> {
        let mut config = Config(ptr::null_mut());
        // SAFETY: the out-pointer is a live local.
        if unsafe { ffi::duckdb_create_config(&mut config.0) } != ffi::DuckDBSuccess {
            return Err(Fault::engine("cannot create a DuckDB configuration"));
        }
        for (name, value) in settings {
            let (name_c, value_c) = (c_string(name)?, c_string(value)?);
            // SAFETY: the configuration and both strings are live, and DuckDB
            // copies the strings.
            let status =
                unsafe { ffi::duckdb_set_config(config.0, name_c.as_ptr(), value_c.as_ptr()) };
            if status != ffi::DuckDBSuccess {
                return Err(Fault::engine(format!(
                    "DuckDB rejected the setting {name} = {value}"
                )));
            }
        }
        let mut database = Database(ptr::null_mut());
        let mut message: *mut c_char = ptr::null_mut();
        // SAFETY: a null path opens a database in memory. The out-pointers are
        // live locals, and the message belongs to the caller, who frees it once.
        unsafe {
            let status = ffi::duckdb_open_ext(ptr::null(), &mut database.0, config.0, &mut message);
            if status != ffi::DuckDBSuccess {
                let fault = Fault::from_duckdb(&text(message));
                ffi::duckdb_free(message.cast());
                return Err(fault);
            }
        }
        Ok(database)
    }
}

struct Connection(ffi::duckdb_connection);

impl Connection {
    fn open(database: &Database) -> Outcome<Self> {
        let mut connection = Connection(ptr::null_mut());
        // SAFETY: the database is open and the out-pointer is a live local.
        if unsafe { ffi::duckdb_connect(database.0, &mut connection.0) } != ffi::DuckDBSuccess {
            return Err(Fault::engine("cannot connect to DuckDB"));
        }
        Ok(connection)
    }
}

struct Statement(ffi::duckdb_prepared_statement);

impl Statement {
    /// Fails unless `sql` is exactly one statement.
    fn prepare(engine: &Engine, sql: &str) -> Outcome<Self> {
        let sql = c_string(sql)?;
        let mut statement = Statement(ptr::null_mut());
        // SAFETY: the connection is open, the text is live, and the error text
        // is copied before the statement that owns it is destroyed.
        unsafe {
            let status = ffi::duckdb_prepare(engine.connection.0, sql.as_ptr(), &mut statement.0);
            if status != ffi::DuckDBSuccess {
                let error = text(ffi::duckdb_prepare_error(statement.0));
                return Err(Fault::from_duckdb(&error));
            }
        }
        Ok(statement)
    }

    fn bind(&self, bindings: Bindings<'_>) -> Outcome<()> {
        // SAFETY: the prepared statement is live.
        let count = unsafe { ffi::duckdb_nparams(self.0) } as usize;
        let parameters = match bindings {
            Bindings::All(values) if values.len() == count => values,
            Bindings::Prefix(values) if values.len() >= count => &values[..count],
            _ => {
                return Err(Fault::engine(
                    "the SQL parameter count does not match the job",
                ))
            }
        };
        for (offset, value) in parameters.iter().enumerate() {
            let index = offset as u64 + 1;
            // SAFETY: the statement is live and indices are one-based. DuckDB
            // copies the UTF-8 bytes before returning. Passing the byte length
            // preserves embedded NULs and avoids reading past the string.
            let status = unsafe {
                match value {
                    Parameter::Bool(v) => ffi::duckdb_bind_boolean(self.0, index, *v),
                    Parameter::Int64(v) => ffi::duckdb_bind_int64(self.0, index, *v),
                    Parameter::Float64(v) if v.is_finite() => {
                        ffi::duckdb_bind_double(self.0, index, *v)
                    }
                    Parameter::Float64(_) => {
                        return Err(Fault::engine("a Float64 parameter must be finite"))
                    }
                    Parameter::String(v) => ffi::duckdb_bind_varchar_length(
                        self.0,
                        index,
                        v.as_ptr().cast(),
                        v.len() as u64,
                    ),
                }
            };
            if status != ffi::DuckDBSuccess {
                return Err(Fault::engine("DuckDB could not bind a query parameter"));
            }
        }
        Ok(())
    }
}

struct ResultSet(ffi::duckdb_result);

impl ResultSet {
    fn empty() -> Self {
        // SAFETY: the C struct holds only integers and pointers, for which zero
        // is valid, and DuckDB treats a zeroed result as empty.
        ResultSet(unsafe { std::mem::zeroed() })
    }

    fn error(&mut self) -> String {
        // SAFETY: the result is live, and the text is copied at once.
        unsafe { text(ffi::duckdb_result_error(&mut self.0)) }
    }

    fn check(&mut self, status: ffi::duckdb_state) -> Outcome<()> {
        if status == ffi::DuckDBSuccess {
            Ok(())
        } else {
            Err(Fault::from_duckdb(&self.error()))
        }
    }
}

struct Config(ffi::duckdb_config);
struct ScalarFunction(ffi::duckdb_scalar_function);
struct LogicalType(ffi::duckdb_logical_type);
struct Chunk(ffi::duckdb_data_chunk);

macro_rules! release_on_drop {
    ($($owner:ty => $destroy:path),* $(,)?) => {$(
        impl Drop for $owner {
            fn drop(&mut self) {
                // SAFETY: the owner holds the only copy of the handle that is
                // still used, and DuckDB accepts a null or empty one.
                unsafe { $destroy(&mut self.0) };
            }
        }
    )*};
}

release_on_drop! {
    Database => ffi::duckdb_close,
    Connection => ffi::duckdb_disconnect,
    Statement => ffi::duckdb_destroy_prepare,
    ResultSet => ffi::duckdb_destroy_result,
    Config => ffi::duckdb_destroy_config,
    ScalarFunction => ffi::duckdb_destroy_scalar_function,
    LogicalType => ffi::duckdb_destroy_logical_type,
    Chunk => ffi::duckdb_destroy_data_chunk,
}

/// # Safety
///
/// `message` must be null or point to a string that ends in NUL.
unsafe fn text(message: *const c_char) -> String {
    if message.is_null() {
        return String::new();
    }
    // SAFETY: the caller guarantees a terminated string.
    unsafe { CStr::from_ptr(message) }
        .to_string_lossy()
        .into_owned()
}

fn c_string(text: &str) -> Outcome<CString> {
    CString::new(text).map_err(|_| Fault::engine("a statement contains a NUL character"))
}
