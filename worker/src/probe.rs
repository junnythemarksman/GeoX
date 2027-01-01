//! Checks the worker's capabilities without opening a dataset or loading extensions.

use geox::job::{Capability, Failure, InputFormat};
use serde_json::Value;

use crate::engine::Engine;
use crate::fault::{Fault, Outcome};

pub fn verify(engine: &Engine, format: InputFormat) -> Outcome<()> {
    // Use the independently checked reference in fixtures/first-run/README.md.
    // Exercise the registered callbacks and the same cell encoding as the plan.
    require(
        engine,
        Capability::H3,
        "SELECT lower(to_hex(geox_h3(geox_degrees(45, 90), geox_degrees(40, 180), 2))) \
         = '822d57fffffffff'",
    )?;
    // Binding a reader to a file can already read it. Instead, check the
    // catalog for every table function used by the selected input format.
    match format {
        InputFormat::Csv => require(
            engine,
            Capability::Csv,
            "SELECT count(*) > 0 FROM duckdb_functions() \
             WHERE function_type = 'table' AND function_name = 'read_csv'",
        ),
        InputFormat::Parquet => require(
            engine,
            Capability::Parquet,
            "SELECT count(DISTINCT function_name) = 2 FROM duckdb_functions() \
             WHERE function_type = 'table' AND function_name IN ('read_parquet', 'parquet_schema')",
        ),
    }
}

fn require(engine: &Engine, capability: Capability, sql: &str) -> Outcome<()> {
    match check(engine, sql) {
        Ok(true) => Ok(()),
        Err(fault) if fault.failure == Failure::Memory => Err(fault),
        _ => Err(Fault::new(
            Failure::Unavailable(capability),
            format!("the {capability:?} capability check failed"),
        )),
    }
}

fn check(engine: &Engine, sql: &str) -> Outcome<bool> {
    let mut rows = engine.select(sql)?;
    let first = rows.next_chunk()?.unwrap_or_default();
    Ok(
        matches!(&first[..], [row] if row.as_slice() == [Value::Bool(true)])
            && rows.next_chunk()?.is_none(),
    )
}
