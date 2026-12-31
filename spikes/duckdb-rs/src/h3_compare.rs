//! Agreement and speed of the H3 implementations on synthetic points.

use std::path::Path;
use std::time::Instant;

use duckdb::Connection;

use crate::{cells, expect, open, Outcome};

pub fn run(extensions: &Path, _fixtures: &Path) -> Outcome<()> {
    let db = open(extensions, true)?;
    db.execute_batch("LOAD h3")?;
    db.register_scalar_function::<cells::H3oCell>("geox_h3o")?;
    // Points on a sphere-wide lattice with irrational steps, plus the poles,
    // the antimeridian and the origin.
    db.execute_batch(
        "CREATE TABLE points AS
         SELECT ((i * 0.6180339887498949) % 1) * 180 - 90 AS lat,
                ((i * 0.7548776662466927) % 1) * 360 - 180 AS lon
         FROM range(1000000) t(i)
         UNION ALL
         SELECT * FROM (VALUES (90.0, 0.0), (-90.0, 0.0), (90.0, 180.0), (0.0, 0.0),
             (0.0, 180.0), (0.0, -180.0), (45.0, 180.0), (45.0, -180.0)) v(lat, lon)",
    )?;
    #[cfg(feature = "h3c")]
    db.register_scalar_function::<cells::H3cCell>("geox_h3c")?;
    let functions: &[&str] = if cfg!(feature = "h3c") {
        &["geox_h3o", "geox_h3c"]
    } else {
        &["geox_h3o"]
    };
    for function in functions {
        for resolution in 0..=15 {
            let (rows, different): (i64, i64) = db.query_row(
                &format!(
                    "SELECT count(*), count(*) FILTER (WHERE {function}(lat, lon, r)
                         IS DISTINCT FROM h3_latlng_to_cell(lat, lon, r))
                     FROM points, (SELECT ?::INTEGER AS r)"
                ),
                [resolution],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            println!(
                "{function} vs community, resolution {resolution}: {different} of {rows} differ"
            );
        }
    }
    time(&db, "geox_h3o")?;
    #[cfg(feature = "h3c")]
    time(&db, "geox_h3c")?;
    time(&db, "h3_latlng_to_cell")?;

    for (lat, lon) in [
        ("91", "40"),
        ("'nan'", "40"),
        ("'inf'", "40"),
        ("45", "400"),
        ("NULL", "40"),
    ] {
        for function in ["geox_h3o", "h3_latlng_to_cell"] {
            let answer = db.query_row(
                &format!("SELECT {function}({lat}::DOUBLE, {lon}::DOUBLE, 2)"),
                [],
                |row| row.get::<_, Option<u64>>(0),
            );
            println!("{function}({lat}, {lon}, 2) = {answer:?}");
        }
    }
    expect(
        "in-domain value",
        cells::h3o_cell(45.0, 40.0, 2),
        Some(0x822d57fffffffff),
    )
}

fn time(db: &Connection, function: &str) -> Outcome<()> {
    let sql = format!("SELECT bit_xor({function}(lat, lon, 9)) FROM points");
    let mut best = f64::INFINITY;
    for _ in 0..5 {
        let start = Instant::now();
        db.query_row(&sql, [], |row| row.get::<_, u64>(0))?;
        best = best.min(start.elapsed().as_secs_f64());
    }
    println!(
        "{function}: {:.0} ms for 1,000,008 rows at resolution 9 (best of 5, 4 threads)",
        best * 1e3
    );
    Ok(())
}
