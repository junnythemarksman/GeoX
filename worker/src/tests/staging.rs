//! Exercise the worker protocol directly. A file header can contain names
//! outside the GeoX identifier grammar, even for otherwise ordinary data.

use std::fs;

use geox::job::{ColumnType, Failure};
use serde_json::json;

use super::{failure, job, read, rows, Folder};

fn csv_name(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// DuckDB's SQL writer cannot express every name allowed by a file. Replace a
/// generated marker of exactly the same byte length in the Parquet metadata.
fn parquet_with_name(folder: &Folder, name: &str) -> String {
    let marker = "z".repeat(name.len());
    let sql = format!("SELECT 11 AS field1, 22 AS {marker}, 33 AS field0");
    let path = folder.parquet("headers.parquet", &sql);
    let mut bytes = fs::read(&path).unwrap();
    let mut replaced = false;
    for i in 0..=bytes.len() - marker.len() {
        let candidate = &mut bytes[i..i + marker.len()];
        if candidate == marker.as_bytes() {
            candidate.copy_from_slice(name.as_bytes());
            replaced = true;
        }
    }
    assert!(replaced);
    fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn reader_aliases_preserve_exact_names_and_declared_order() {
    use ColumnType::Int64;
    let folder = Folder::new();
    for name in [
        "a\"b, '$1 ?; --",
        "c1\" FROM input; SELECT 5; --",
        "field2",
        "field1suffix",
        "経度\u{a0}é",
        "prefix\0suffix",
    ] {
        let csv = folder.write(
            "headers.csv",
            format!("field1,{},field0\n11,22,33\n", csv_name(name)),
        );
        let parquet = parquet_with_name(&folder, name);
        for path in [csv, parquet] {
            let columns = [("field0", Int64), (name, Int64), ("field1", Int64)];
            let request = job(
                path.clone(),
                &columns,
                "SELECT c1, c2, c3 FROM input",
                &["a", "b", "c"],
            );
            let result = rows(&request).unwrap_or_else(|e| panic!("{path} {name:?} {e:?}"));
            assert_eq!(result, json!([[33, 22, 11]]), "{path} {name:?}");
            // An unused unusual name must not affect ordinary columns.
            assert_eq!(read(path.clone(), "field0", Int64).unwrap(), json!([33]));
            if name.contains('\0') {
                let fault = read(path, "prefix", Int64).unwrap_err();
                assert_eq!(fault.failure, Failure::Schema);
            }
        }
    }
}

#[test]
fn csv_conversion_messages_are_bound_in_declared_order() {
    let folder = Folder::new();
    let name = "field2') || '$5 ? \"経度\0tail";
    let path = folder.write(
        "error.csv",
        format!("{},note,active\ninvalid,ok,true\n", csv_name(name)),
    );
    let declared = [
        ("note", ColumnType::String),
        ("active", ColumnType::Bool),
        (name, ColumnType::Int64),
    ];
    let request = job(path, &declared, "SELECT c3 FROM input", &["result"]);
    let (kind, message) = failure(&request);
    assert_eq!(kind, Failure::Schema);
    assert_eq!(
        message,
        format!("the column {name:?} is declared as Int64 but holds the value invalid")
    );
}

#[test]
fn duplicate_unusual_headers_fail_even_if_the_column_is_unused() {
    let folder = Folder::new();
    let name = "field1";
    let csv = folder.write("headers.csv", "field1,\"field1\",field0\n11,22,33\n");
    let parquet = parquet_with_name(&folder, name);
    for path in [csv, parquet] {
        let fault = read(path, "field0", ColumnType::Int64).unwrap_err();
        assert_eq!(fault.failure, Failure::DuplicateHeader);
        assert_eq!(
            fault.message,
            "the input names the column \"field1\" more than once"
        );
    }
}
