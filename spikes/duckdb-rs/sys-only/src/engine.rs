//! A thin safe layer over the parts of the DuckDB C API that a plan needs.

use std::ffi::{c_char, CStr, CString};
use std::ptr;

use libduckdb_sys as ffi;

pub type Outcome<T> = Result<T, String>;

pub enum Value<'a> {
    Text(&'a str),
    Integer(i32),
}

pub struct Engine {
    database: ffi::duckdb_database,
    connection: ffi::duckdb_connection,
}

impl Engine {
    pub fn open(settings: &[(&str, &str)]) -> Outcome<Self> {
        let mut engine = Engine {
            database: ptr::null_mut(),
            connection: ptr::null_mut(),
        };
        // SAFETY: every out-pointer refers to a live local. The configuration
        // and the error message are released on each path that created them.
        unsafe {
            let mut config = ptr::null_mut();
            if ffi::duckdb_create_config(&mut config) != ffi::DuckDBSuccess {
                return Err("cannot create a configuration".into());
            }
            for (name, value) in settings {
                let (name_c, value_c) = (c_string(name)?, c_string(value)?);
                let status = ffi::duckdb_set_config(config, name_c.as_ptr(), value_c.as_ptr());
                if status != ffi::DuckDBSuccess {
                    ffi::duckdb_destroy_config(&mut config);
                    return Err(format!("DuckDB rejected the setting {name}"));
                }
            }
            let mut message: *mut c_char = ptr::null_mut();
            let status =
                ffi::duckdb_open_ext(ptr::null(), &mut engine.database, config, &mut message);
            ffi::duckdb_destroy_config(&mut config);
            if status != ffi::DuckDBSuccess {
                let text = text(message);
                ffi::duckdb_free(message.cast());
                return Err(text);
            }
            if ffi::duckdb_connect(engine.database, &mut engine.connection) != ffi::DuckDBSuccess {
                return Err("cannot connect".into());
            }
        }
        Ok(engine)
    }

    /// Runs one statement and returns rows of (UBIGINT, BIGINT). A statement
    /// without a result, such as LOAD or SET, returns no rows.
    pub fn query(&self, sql: &str, values: &[Value]) -> Outcome<Vec<(u64, i64)>> {
        let sql = c_string(sql)?;
        // SAFETY: the statement and the result are destroyed on every path.
        // The bound text stays alive until the call returns, and DuckDB copies it.
        unsafe {
            let mut statement = ptr::null_mut();
            if ffi::duckdb_prepare(self.connection, sql.as_ptr(), &mut statement)
                != ffi::DuckDBSuccess
            {
                let error = text(ffi::duckdb_prepare_error(statement));
                ffi::duckdb_destroy_prepare(&mut statement);
                return Err(error);
            }
            let mut bound = true;
            for (index, value) in (1u64..).zip(values) {
                let status = match value {
                    Value::Text(text) => ffi::duckdb_bind_varchar_length(
                        statement,
                        index,
                        text.as_ptr().cast(),
                        text.len() as u64,
                    ),
                    Value::Integer(number) => ffi::duckdb_bind_int32(statement, index, *number),
                };
                bound &= status == ffi::DuckDBSuccess;
            }
            if !bound {
                ffi::duckdb_destroy_prepare(&mut statement);
                return Err("cannot bind a parameter".into());
            }
            let mut result = std::mem::zeroed::<ffi::duckdb_result>();
            let status = ffi::duckdb_execute_prepared(statement, &mut result);
            let rows = if status == ffi::DuckDBSuccess {
                read_rows(&mut result)
            } else {
                Err(text(ffi::duckdb_result_error(&mut result)))
            };
            ffi::duckdb_destroy_result(&mut result);
            ffi::duckdb_destroy_prepare(&mut statement);
            rows
        }
    }

    /// Registers `name(DOUBLE, DOUBLE, INTEGER) -> UBIGINT`.
    pub fn register_cell_function(&self, name: &str) -> Outcome<()> {
        let name = c_string(name)?;
        // SAFETY: DuckDB copies the types and the function, so all of the
        // handles are destroyed here after registration.
        unsafe {
            let mut function = ffi::duckdb_create_scalar_function();
            ffi::duckdb_scalar_function_set_name(function, name.as_ptr());
            for kind in [
                ffi::DUCKDB_TYPE_DUCKDB_TYPE_DOUBLE,
                ffi::DUCKDB_TYPE_DUCKDB_TYPE_DOUBLE,
                ffi::DUCKDB_TYPE_DUCKDB_TYPE_INTEGER,
            ] {
                let mut logical = ffi::duckdb_create_logical_type(kind);
                ffi::duckdb_scalar_function_add_parameter(function, logical);
                ffi::duckdb_destroy_logical_type(&mut logical);
            }
            let mut logical = ffi::duckdb_create_logical_type(ffi::DUCKDB_TYPE_DUCKDB_TYPE_UBIGINT);
            ffi::duckdb_scalar_function_set_return_type(function, logical);
            ffi::duckdb_destroy_logical_type(&mut logical);
            ffi::duckdb_scalar_function_set_function(function, Some(cells));
            let status = ffi::duckdb_register_scalar_function(self.connection, function);
            ffi::duckdb_destroy_scalar_function(&mut function);
            if status != ffi::DuckDBSuccess {
                return Err("cannot register the H3 function".into());
            }
        }
        Ok(())
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        // SAFETY: both calls accept a null handle and reset the handle.
        unsafe {
            ffi::duckdb_disconnect(&mut self.connection);
            ffi::duckdb_close(&mut self.database);
        }
    }
}

/// Requires a successful result whose two columns are UBIGINT and BIGINT, or
/// a result that returns no rows of interest.
unsafe fn read_rows(result: &mut ffi::duckdb_result) -> Outcome<Vec<(u64, i64)>> {
    let mut rows = Vec::new();
    if ffi::duckdb_column_count(result) != 2
        || ffi::duckdb_column_type(result, 0) != ffi::DUCKDB_TYPE_DUCKDB_TYPE_UBIGINT
        || ffi::duckdb_column_type(result, 1) != ffi::DUCKDB_TYPE_DUCKDB_TYPE_BIGINT
    {
        return Ok(rows);
    }
    loop {
        let mut chunk = ffi::duckdb_fetch_chunk(*result);
        if chunk.is_null() {
            break;
        }
        let keys = ffi::duckdb_data_chunk_get_vector(chunk, 0);
        let counts = ffi::duckdb_data_chunk_get_vector(chunk, 1);
        let key_data = ffi::duckdb_vector_get_data(keys).cast::<u64>();
        let count_data = ffi::duckdb_vector_get_data(counts).cast::<i64>();
        for row in 0..ffi::duckdb_data_chunk_get_size(chunk) as usize {
            if is_null(keys, row) || is_null(counts, row) {
                ffi::duckdb_destroy_data_chunk(&mut chunk);
                return Err("unexpected null in the result".into());
            }
            rows.push((*key_data.add(row), *count_data.add(row)));
        }
        ffi::duckdb_destroy_data_chunk(&mut chunk);
    }
    let error = text(ffi::duckdb_result_error(result));
    if error.is_empty() {
        Ok(rows)
    } else {
        Err(error)
    }
}

/// Domain: latitude in [-90, 90], longitude in [-180, 180], resolution in 0..=15.
fn cell(lat: f64, lon: f64, resolution: i32) -> Option<u64> {
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return None;
    }
    let resolution = h3o::Resolution::try_from(u8::try_from(resolution).ok()?).ok()?;
    let point = h3o::LatLng::new(lat, lon).ok()?;
    Some(u64::from(point.to_cell(resolution)))
}

/// DuckDB calls this once per chunk. A panic here aborts the process, because
/// Rust does not unwind through an `extern "C"` function.
unsafe extern "C" fn cells(
    info: ffi::duckdb_function_info,
    input: ffi::duckdb_data_chunk,
    output: ffi::duckdb_vector,
) {
    let columns = [0, 1, 2].map(|index| ffi::duckdb_data_chunk_get_vector(input, index));
    let lat = ffi::duckdb_vector_get_data(columns[0]).cast::<f64>();
    let lon = ffi::duckdb_vector_get_data(columns[1]).cast::<f64>();
    let resolution = ffi::duckdb_vector_get_data(columns[2]).cast::<i32>();
    let cells = ffi::duckdb_vector_get_data(output).cast::<u64>();
    for row in 0..ffi::duckdb_data_chunk_get_size(input) as usize {
        if columns.iter().any(|column| is_null(*column, row)) {
            ffi::duckdb_vector_ensure_validity_writable(output);
            let validity = ffi::duckdb_vector_get_validity(output);
            ffi::duckdb_validity_set_row_invalid(validity, row as u64);
            continue;
        }
        match cell(*lat.add(row), *lon.add(row), *resolution.add(row)) {
            Some(index) => *cells.add(row) = index,
            None => {
                let message = c"invalid coordinate or resolution";
                ffi::duckdb_scalar_function_set_error(info, message.as_ptr());
                return;
            }
        }
    }
}

unsafe fn is_null(vector: ffi::duckdb_vector, row: usize) -> bool {
    let validity = ffi::duckdb_vector_get_validity(vector);
    !validity.is_null() && !ffi::duckdb_validity_row_is_valid(validity, row as u64)
}

unsafe fn text(message: *const c_char) -> String {
    if message.is_null() {
        return String::new();
    }
    CStr::from_ptr(message).to_string_lossy().into_owned()
}

fn c_string(text: &str) -> Outcome<CString> {
    CString::new(text).map_err(|_| "text contains a NUL byte".into())
}
