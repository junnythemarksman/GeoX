//! Runs the first-run fixtures through the DuckDB C API without Arrow.

mod engine;

use std::fs;
use std::path::Path;

use engine::{Engine, Outcome, Value};
use serde_json::json;

fn main() -> Outcome<()> {
    let mut args = std::env::args().skip(1);
    let usage = "usage: geox-duckdb-sys-probe EXTENSION_DIR FIXTURE_DIR";
    let extensions = args.next().ok_or(usage)?;
    let fixtures = args.next().ok_or(usage)?;
    let fixtures = fs::canonicalize(fixtures).map_err(|error| error.to_string())?;

    let engine = Engine::open(&[
        ("extension_directory", &extensions),
        ("autoinstall_known_extensions", "false"),
        ("autoload_known_extensions", "false"),
        ("allow_community_extensions", "false"),
        ("temp_directory", ""),
        ("memory_limit", "1GB"),
        ("threads", "4"),
    ])?;
    engine.query("LOAD spatial", &[])?;
    engine.register_cell_function("geox_h3")?;
    let folder = fixtures.to_str().ok_or("fixture path is not UTF-8")?;
    engine.query("SET allowed_directories = [?]", &[Value::Text(folder)])?;
    engine.query("SET enable_external_access = false", &[])?;
    engine.query("SET lock_configuration = true", &[])?;

    for (input, expected) in [
        ("pings.csv", "expected.json"),
        ("reordered.csv", "expected.json"),
        ("pings.parquet", "expected.json"),
        ("multi-cell.csv", "multi-cell.expected.json"),
    ] {
        let rows = count_cells(&engine, &fixtures.join(input))?;
        let bytes = fs::read(fixtures.join(expected)).map_err(|error| error.to_string())?;
        let expected: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
        if rows != expected {
            return Err(format!("{input}: expected {expected}, got {rows}"));
        }
        println!("{input}: {rows}");
    }
    match count_cells(&engine, &fixtures.join("invalid-coordinate.csv")) {
        Ok(rows) => return Err(format!("invalid-coordinate.csv was accepted: {rows}")),
        Err(error) => println!("invalid-coordinate.csv: rejected ({error})"),
    }
    match engine.query(
        "SELECT 1::UBIGINT, count(*) FROM read_text('/etc/passwd')",
        &[],
    ) {
        Ok(_) => return Err("the lockdown did not hold".into()),
        Err(error) => println!("read outside the fixtures: refused ({error})"),
    }
    Ok(())
}

fn count_cells(engine: &Engine, input: &Path) -> Outcome<serde_json::Value> {
    let scan = if input
        .extension()
        .is_some_and(|extension| extension == "csv")
    {
        "read_csv(?, header = true, types = {'lon': 'DOUBLE', 'lat': 'DOUBLE'})"
    } else {
        "read_parquet(?)"
    };
    let rows = engine.query(
        &format!(
            "WITH points AS (
                 SELECT ST_Point(lon, lat) AS p FROM {scan}
                 WHERE lon IS NOT NULL AND lat IS NOT NULL
             )
             SELECT geox_h3(ST_Y(p), ST_X(p), ?) AS cell, count(*) AS events
             FROM points GROUP BY cell ORDER BY cell"
        ),
        &[
            Value::Text(input.to_str().ok_or("input path is not UTF-8")?),
            Value::Integer(2),
        ],
    )?;
    Ok(rows
        .into_iter()
        .map(|(cell, events)| json!({"cell": format!("{cell:x}"), "events": events}))
        .collect())
}
