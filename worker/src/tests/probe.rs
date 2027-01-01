use geox::job::{Capability, Failure, InputFormat};

use super::{first_run, Engine, MEMORY};
use crate::{probe, run};

#[test]
fn a_broken_h3_function_fails_before_the_csv_header_is_read() {
    let job = first_run("duplicate-header.csv");
    for definition in [
        "geox_h3(a, b, c) AS 0::UBIGINT",
        "geox_h3(a, b, c) AS error('no H3')",
        "geox_h3_parent(a, b) AS a",
        "geox_h3_area(a) AS 0.0",
        "geox_h3_boundary(a) AS '[]'",
    ] {
        let engine = Engine::open(MEMORY).unwrap();
        engine
            .execute(&format!("CREATE TEMP MACRO {definition}"))
            .unwrap();
        let fault = run::execute(engine, &job).unwrap_err();
        assert_eq!(fault.failure, Failure::Unavailable(Capability::H3));
    }
}

#[test]
fn broken_distance_callbacks_fail_before_the_reader() {
    for function in ["geox_planar_distance", "geox_great_circle_distance"] {
        let engine = Engine::open(MEMORY).unwrap();
        engine
            .execute(&format!("CREATE TEMP MACRO {function}(a, b, c, d) AS 0.0"))
            .unwrap();
        let fault = run::execute(engine, &first_run("duplicate-header.csv")).unwrap_err();
        assert_eq!(fault.failure, Failure::Unavailable(Capability::Distance));
    }
}

#[test]
fn only_the_selected_reader_and_its_schema_functions_are_required() {
    let engine = Engine::open(MEMORY).unwrap();
    // Simulate a build with no parquet_schema function. Overloads of a
    // single reader must not be mistaken for the three functions Parquet needs.
    engine
        .execute(
            "CREATE TEMP MACRO duckdb_functions() AS TABLE \
             SELECT 'table' AS function_type, name AS function_name \
             FROM (VALUES ('read_csv'), ('read_parquet'), ('read_parquet')) AS t(name)",
        )
        .unwrap();
    probe::verify(&engine, InputFormat::Csv).unwrap();
    let fault = probe::verify(&engine, InputFormat::Parquet).unwrap_err();
    assert_eq!(fault.failure, Failure::Unavailable(Capability::Parquet));

    engine
        .execute(
            "CREATE OR REPLACE TEMP MACRO duckdb_functions() AS TABLE \
             SELECT 'table' AS function_type, name AS function_name \
             FROM (VALUES ('read_parquet'), ('parquet_schema'), ('parquet_kv_metadata')) AS t(name)",
        )
        .unwrap();
    probe::verify(&engine, InputFormat::Parquet).unwrap();
    let fault = run::execute(engine, &first_run("duplicate-header.csv")).unwrap_err();
    assert_eq!(fault.failure, Failure::Unavailable(Capability::Csv));
}

#[test]
fn broken_area_callbacks_fail_before_the_reader() {
    for function in ["geox_planar_area", "geox_spherical_area"] {
        let engine = Engine::open(MEMORY).unwrap();
        engine
            .execute(&format!("CREATE TEMP MACRO {function}(a) AS 0.0"))
            .unwrap();
        let fault = run::execute(engine, &first_run("duplicate-header.csv")).unwrap_err();
        assert_eq!(fault.failure, Failure::Unavailable(Capability::Area));
    }
}

#[test]
fn a_broken_polygon_stage_fails_before_the_reader() {
    let mut job = first_run("duplicate-header.csv");
    job.input.format = InputFormat::Parquet;
    job.query.input_columns[0].ty = geox::job::ColumnType::Polygon;
    let engine = Engine::open(MEMORY).unwrap();
    engine
        .execute("CREATE TEMP MACRO geox_wkb_polygon(a, b, c) AS ''")
        .unwrap();
    let fault = run::execute(engine, &job).unwrap_err();
    assert_eq!(fault.failure, Failure::Unavailable(Capability::Geos));
}
