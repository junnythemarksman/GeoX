//! Schema discovery must not depend on a source program, data or a worker.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::{json, Value};

use super::cli::fresh_directory;

const PROJECT: &str = r#"
[project]
name = "private_project"
language = "0.1"
[datasets.pings]
path = "private_root/private_data.csv"
format = "csv"
[datasets.pings.schema]
lon = "Float64?"
lat = "Float64"
[datasets.private_other]
path = "private_root/private_other.csv"
format = "csv"
schema = { private_field = "String" }
[policy]
read_roots = ["private_root"]
write_roots = ["private_output"]
network = false
max_input_bytes = 12345678
max_output_rows = 10000
timeout_ms = 10000
"#;

fn invoke(directory: &Path, args: &[&str], exit: i32) -> Output {
    let result = Command::new(env!("CARGO_BIN_EXE_geox"))
        .current_dir(directory)
        .env("GEOX_WORKER", directory.join("missing-worker"))
        .args(args)
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(exit), "{result:?}");
    for stream in [&result.stdout, &result.stderr] {
        let text = std::str::from_utf8(stream).unwrap();
        assert!(!text.contains("private_"), "{text}");
        assert!(!text.contains("12345678"), "{text}");
        assert!(!text.contains(directory.to_str().unwrap()), "{text}");
    }
    result
}

fn schema_json(directory: &Path, name: &str, exit: i32) -> Value {
    let output = invoke(directory, &["schema", name, "--json"], exit);
    assert!(output.stderr.is_empty());
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn only_the_requested_declaration_even_without_data() {
    let directory = fresh_directory("schema-declared");
    fs::write(directory.join("geox.toml"), PROJECT).unwrap();
    let report = schema_json(&directory, "pings", 0);
    assert_eq!(
        report,
        json!({
            "schema_version": 1,
            "ok": true,
            "diagnostics": [],
            "schema": {
                "schema_version": 1,
                "source": "manifest",
                "dataset": "pings",
                "format": "csv",
                "fields": [
                    {"name": "lon", "type": "Float64", "nullable": true, "crs": null},
                    {"name": "lat", "type": "Float64", "nullable": false, "crs": null},
                ]
            }
        })
    );
    let output = invoke(&directory, &["schema", "--", "pings"], 0);
    assert!(output.stderr.is_empty());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("lon: Float64?"));
    assert!(text.contains("lat: Float64"));
    assert!(!text.contains("CRS84"));
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);

    // Opening a pipe for reading would wait for a writer.
    #[cfg(unix)]
    {
        fs::create_dir(directory.join("private_root")).unwrap();
        let status = Command::new("mkfifo")
            .arg(directory.join("private_root/private_data.csv"))
            .status()
            .unwrap();
        assert!(status.success());
        assert_eq!(schema_json(&directory, "pings", 0), report);
    }
}

#[test]
fn geometry_crs_is_explicit_and_field_specific() {
    let directory = fresh_directory("schema-geometry");
    let manifest = PROJECT.replace("csv", "parquet").replace(
        "lon = \"Float64?\"",
        r#"position = "Point<OGC:CRS84>"
zones = "MultiPolygon<EPSG:3857>"
time = "Timestamp<UTC,ms>?""#,
    );
    fs::write(directory.join("geox.toml"), manifest).unwrap();
    let schema = &schema_json(&directory, "pings", 0)["schema"];
    assert_eq!(schema["format"], "parquet");
    assert_eq!(
        schema["fields"],
        json!([
            {"name": "position", "type": "Point<OGC:CRS84>", "nullable": false, "crs": "OGC:CRS84"},
            {"name": "zones", "type": "MultiPolygon<EPSG:3857>", "nullable": false, "crs": "EPSG:3857"},
            {"name": "time", "type": "Timestamp<UTC,ms>", "nullable": true, "crs": null},
            {"name": "lat", "type": "Float64", "nullable": false, "crs": null},
        ])
    );
}

#[test]
fn errors_do_not_disclose_operands_or_manifest_contents() {
    let directory = fresh_directory("schema-errors");
    assert_eq!(
        schema_json(&directory, "pings", 2)["diagnostics"][0]["code"],
        "GX-MANIFEST-001"
    );
    for (manifest, name, code) in [
        (PROJECT.to_owned(), "private_unknown", "GX-BIND-002"),
        (PROJECT.to_owned(), "--private_option", "GX-CLI-001"),
        (
            PROJECT.replace("private_root/", "../private_root/"),
            "pings",
            "GX-MANIFEST-009",
        ),
        (
            PROJECT.replace("Float64?", "private_type"),
            "pings",
            "GX-MANIFEST-006",
        ),
        (
            PROJECT.replace("network", "private_key"),
            "pings",
            "GX-MANIFEST-003",
        ),
        (
            "private_key = 1\nprivate_key = 2".to_owned(),
            "pings",
            "GX-MANIFEST-002",
        ),
    ] {
        fs::write(directory.join("geox.toml"), manifest).unwrap();
        let report = schema_json(&directory, name, 2);
        assert_eq!(report["ok"], false);
        assert!(report.get("schema").is_none());
        let errors = report["diagnostics"].as_array().unwrap();
        assert!(errors.iter().any(|error| error["code"] == code), "{report}");
        for error in errors {
            assert_eq!(error["actual"], Value::Null);
            assert_eq!(error["expected"], Value::Null);
            assert_eq!(error["fixes"], json!([]));
        }
        let text = invoke(&directory, &["schema", name], 2);
        assert!(text.stdout.is_empty());
        assert!(String::from_utf8(text.stderr).unwrap().contains(code));
    }
}
