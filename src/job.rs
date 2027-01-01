//! What `geox run` and `geox preview` send to the worker and what comes back.
//!
//! The parent writes one [`Job`] as JSON to the worker's standard input and
//! closes it. The worker writes one [`Reply`] as JSON to standard output and
//! exits with status 0, also when the reply is a failure. Any other exit means
//! the worker itself broke. The parent enforces the timeout by ending it.
//!
//! Protocol 6 adds [`Failure::Projection`] and retains the protocol 5 requirement
//! to pass a pinned input and an empty, sealable memfd across exec.
//! The parent applies file and syscall restrictions before launching the
//! worker. DuckDB and the input digest consume the same sealed copy.
//!
//! The worker copies the input into a table named `input` that has exactly the
//! columns of [`Query::input_columns`] in that order, named `c1`, `c2` and so
//! on, so the SQL must address them by position. It then disables file access
//! and locks the configuration before it runs any SQL of the query. It defines
//! two functions for that SQL:
//!
//! - `geox_h3(lat DOUBLE, lon DOUBLE, resolution INTEGER) -> UBIGINT`
//! - `geox_degrees(value DOUBLE, max DOUBLE) -> DOUBLE`, which returns `value`
//!   and fails when it is outside `[-max, max]` or not finite.
//!
//! Both return null for a null argument and report a bad value as
//! [`Failure::Coordinate`].

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const JOB_VERSION: u32 = 6;

/// Bound the anonymous file separately from DuckDB and worker memory.
pub const MAX_SNAPSHOT_BYTES: u64 = 256 << 20;

/// Prefix for schema errors raised in DuckDB by both input staging and
/// compiled validation queries. The worker strips it to classify the failure.
pub const SCHEMA_MARK: &str = "geox-schema: ";

/// Exact error text raised by the SQL validation branch for Web Mercator.
pub const WEB_MERCATOR_MARK: &str = "geox-web-mercator: latitude outside map extent";

#[derive(Debug, Serialize, Deserialize)]
pub struct Job {
    pub version: u32,
    pub input: Input,
    pub query: Query,
    /// Maximum size of the file when the worker opens it, in bytes.
    pub max_input_bytes: u64,
    /// More result rows than this is [`Failure::RowLimit`].
    pub max_rows: u64,
    /// A preview retains only the first N rows. It still checks the complete
    /// result against `max_rows` and all data contracts.
    pub preview_limit: Option<u64>,
    pub memory_limit_bytes: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Input {
    /// The worker's local /proc/self/fd/N path. No host filename is sent.
    pub path: String,
    /// Required by the worker. The parent pins the approved input with O_PATH.
    pub inherited_fd: Option<i32>,
    /// The sole writable file in the worker is an anonymous, non-executable
    /// memfd. The worker seals it before handing it to DuckDB.
    pub snapshot_fd: Option<i32>,
    pub format: InputFormat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputFormat {
    Csv,
    Parquet,
}

/// Literal values travel separately from the SQL. Type tags distinguish
/// integers from floats even when both represent a whole number.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub enum Parameter {
    Bool(bool),
    Int64(i64),
    Float64(f64),
    String(String),
}

/// The SQL of one program. It depends on the program and not on any data.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Query {
    /// The declared dataset fields. The input may hold them in any order.
    pub input_columns: Vec<Column>,
    /// In IR traversal order, numbered from $1. The result uses all of them.
    /// Each count uses the prefix belonging to its common table expressions.
    pub parameters: Vec<Parameter>,
    /// The result. Its columns are BIGINT, DOUBLE, BOOLEAN or VARCHAR only.
    pub sql: String,
    /// One BIGINT: the input rows that pass every filter before the first
    /// aggregation.
    pub processed_sql: String,
    /// One BIGINT: the rows that the aggregation produces. `None` without one.
    pub groups_sql: Option<String>,
    /// The result columns, in the order of `sql`.
    pub output: Vec<OutputColumn>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Column {
    pub name: String,
    pub ty: ColumnType,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColumnType {
    Float64,
    Int64,
    Bool,
    String,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputColumn {
    pub name: String,
    /// The column is VARCHAR that holds a JSON value, which the worker embeds.
    pub json: bool,
}

/// Facts that only the worker can collect from the opened file and its build.
#[derive(Debug, Serialize, Deserialize)]
pub struct Provenance {
    pub input_bytes: u64,
    pub input_hash: String,
    pub worker: String,
    pub duckdb: String,
    pub h3o: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Reply {
    Done {
        provenance: Provenance,
        /// One array per row, in the order of [`Query::output`].
        rows: Vec<Vec<Value>>,
        /// Full result cardinality, including rows omitted from a preview.
        output_rows: u64,
        input_rows: u64,
        processed_rows: u64,
        groups: Option<u64>,
    },
    Failed {
        failure: Failure,
        message: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Capability {
    DuckDb,
    H3,
    Csv,
    Parquet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Failure {
    /// A required capability failed its check before opening the dataset.
    Unavailable(Capability),
    /// The opened file is larger than the allowed size.
    InputSize {
        bytes: u64,
    },
    /// The input names a column twice.
    DuplicateHeader,
    /// A declared column is missing or cannot be read as its declared type.
    Schema,
    /// A coordinate is outside its range.
    Coordinate,
    /// A valid geographic point is outside the projection domain.
    Projection,
    RowLimit,
    Memory,
    /// Any other error of the engine or of the input.
    Engine,
}
