use geox::job::{Capability, Failure, InputFormat};

use super::{first_run, Engine, MEMORY};
use crate::{probe, run};

#[test]
fn a_broken_h3_function_fails_before_the_csv_header_is_read() {
    let job = first_run("duplicate-header.csv");
    for body in ["0::UBIGINT", "error('no H3')"] {
        let engine = Engine::open(MEMORY).unwrap();
        engine
            .execute(&format!("CREATE TEMP MACRO geox_h3(a, b, c) AS {body}"))
            .unwrap();
        let fault = run::execute(engine, &job).unwrap_err();
        assert_eq!(fault.failure, Failure::Unavailable(Capability::H3));
    }
}

#[test]
fn only_the_selected_reader_and_its_schema_functions_are_required() {
    let engine = Engine::open(MEMORY).unwrap();
    // Simulate a build with no parquet_schema function. Overloads of a
    // single reader must not be mistaken for the two functions Parquet needs.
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
             FROM (VALUES ('read_parquet'), ('parquet_schema')) AS t(name)",
        )
        .unwrap();
    probe::verify(&engine, InputFormat::Parquet).unwrap();
    let fault = run::execute(engine, &first_run("duplicate-header.csv")).unwrap_err();
    assert_eq!(fault.failure, Failure::Unavailable(Capability::Csv));
}
