//! The canonical query over CSV and Parquet, once per H3 implementation.

use std::fs;
use std::path::Path;

use duckdb::{params, Connection};
use serde_json::{json, Value};

use crate::{cells, expect, open, Outcome};

const CASES: [(&str, &str); 4] = [
    ("pings.csv", "expected.json"),
    ("reordered.csv", "expected.json"),
    ("pings.parquet", "expected.json"),
    ("multi-cell.csv", "multi-cell.expected.json"),
];

pub fn run(extensions: &Path, fixtures: &Path) -> Outcome<()> {
    let db = open(extensions, false)?;
    db.execute_batch("LOAD spatial")?;
    db.register_scalar_function::<cells::H3oCell>("geox_h3o")?;
    describe(&db)?;
    check_cases(&db, "geox_h3o", fixtures)?;

    #[cfg(feature = "h3c")]
    {
        db.register_scalar_function::<cells::H3cCell>("geox_h3c")?;
        check_cases(&db, "geox_h3c", fixtures)?;
    }

    let community = open(extensions, true)?;
    match community.execute_batch("LOAD spatial; LOAD h3") {
        Ok(()) => {
            describe(&community)?;
            check_cases(&community, "h3_latlng_to_cell", fixtures)?;
        }
        Err(error) => println!("community h3 unavailable: {error}"),
    }
    Ok(())
}

fn describe(db: &Connection) -> Outcome<()> {
    let mut statement = db.prepare(
        "SELECT extension_name, extension_version, install_mode FROM duckdb_extensions()
         WHERE loaded ORDER BY extension_name",
    )?;
    let loaded = statement
        .query_map([], |row| {
            Ok(format!(
                "{} {} {}",
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                row.get::<_, Option<String>>(2)?.unwrap_or_default(),
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    println!("loaded: {}", loaded.join(", "));
    Ok(())
}

fn check_cases(db: &Connection, function: &str, fixtures: &Path) -> Outcome<()> {
    for (input, expected) in CASES {
        let rows = count_cells(db, function, &fixtures.join(input))?;
        let expected: Value = serde_json::from_slice(&fs::read(fixtures.join(expected))?)?;
        expect(input, &rows, &expected)?;
        println!("{function} {input}: {rows}");
    }
    // Swapped axes must give a different cell, or the test proves nothing.
    let swapped: u64 = db.query_row(
        &format!("SELECT {function}(ST_X(p), ST_Y(p), ?) FROM (SELECT ST_Point(?, ?) AS p)"),
        params![2, 40.0, 45.0],
        |row| row.get(0),
    )?;
    expect(
        "swapped axes",
        format!("{swapped:x}").as_str(),
        "822c07fffffffff",
    )?;

    match count_cells(db, function, &fixtures.join("invalid-coordinate.csv")) {
        Ok(rows) => println!("{function} invalid-coordinate.csv: ACCEPTED {rows}"),
        Err(error) => println!("{function} invalid-coordinate.csv: rejected ({error})"),
    }
    match count_cells(db, function, &fixtures.join("duplicate-header.csv")) {
        Ok(rows) => println!("{function} duplicate-header.csv: ACCEPTED {rows}"),
        Err(error) => println!("{function} duplicate-header.csv: rejected ({error})"),
    }
    Ok(())
}

/// Binds the path and the resolution. The function name is one of three
/// constants in this file, never input.
fn count_cells(db: &Connection, function: &str, input: &Path) -> Outcome<Value> {
    let scan = if input
        .extension()
        .is_some_and(|extension| extension == "csv")
    {
        "read_csv(?, header = true, types = {'lon': 'DOUBLE', 'lat': 'DOUBLE'})"
    } else {
        "read_parquet(?)"
    };
    let mut statement = db.prepare(&format!(
        "WITH points AS (
             SELECT ST_Point(lon, lat) AS p FROM {scan}
             WHERE lon IS NOT NULL AND lat IS NOT NULL
         )
         SELECT {function}(ST_Y(p), ST_X(p), ?) AS cell, count(*) AS events
         FROM points GROUP BY cell ORDER BY cell"
    ))?;
    let path = input.to_str().ok_or("input path is not UTF-8")?;
    let rows = statement
        .query_map(params![path, 2], |row| {
            let cell: u64 = row.get(0)?;
            let events: i64 = row.get(1)?;
            Ok(json!({"cell": format!("{cell:x}"), "events": events}))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Value::Array(rows))
}
