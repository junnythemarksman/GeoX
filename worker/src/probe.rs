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
        "SELECT lower(to_hex(cell)) = '822d57fffffffff' \
            AND lower(to_hex(geox_h3_parent(cell, 1))) = '812d7ffffffffff' \
            AND geox_h3_measurable(cell) = cell \
            AND geox_h3_measurable(geox_h3(90, 0, 15)) IS NULL \
            AND abs(geox_h3_area(cell) - 85321695725.40309) < 0.1 \
            AND starts_with(geox_h3_boundary(cell), '[[38.77754619') \
         FROM (SELECT geox_h3(geox_degrees(45, 90), geox_degrees(40, 180), 2) AS cell)",
    )?;
    require(
        engine,
        Capability::Distance,
        "SELECT geox_planar_distance(1, 2, 4, 6) = 5 \
            AND abs(geox_great_circle_distance(179, 0, -179, 0) - 222390.1604670658) < 1e-6",
    )?;
    require(
        engine,
        Capability::Area,
        r#"SELECT geox_planar_area(g) = 1
           AND abs(geox_spherical_area(g) - 12363718145.180046) < 1e-4
           FROM (SELECT '{"type":"Polygon","coordinates":[[[0,0],[1,0],[1,1],[0,1],[0,0]]]}' AS g)"#,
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
            "SELECT count(DISTINCT function_name) = 3 FROM duckdb_functions() \
             WHERE function_type = 'table' AND function_name IN ('read_parquet', 'parquet_schema', 'parquet_kv_metadata')",
        ),
    }
}

/// Verify the optional staging callback and GEOS orientation on a
/// clockwise triangle before the input is copied or opened by DuckDB.
pub fn polygon(engine: &Engine) -> Outcome<()> {
    let triangle =
        geox::spatial::PolygonGeometry::Polygon(vec![vec![[0., 0.], [0., 2.], [1., 0.], [0., 0.]]]);
    let hex: String = triangle
        .wkb()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    require(
        engine,
        Capability::Geos,
        &format!(
            r#"SELECT geox_wkb_polygon(from_hex('{hex}'), false, true) =
           '{{"type":"Polygon","coordinates":[[[0.0,0.0],[1.0,0.0],[0.0,2.0],[0.0,0.0]]]}}'"#
        ),
    )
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
