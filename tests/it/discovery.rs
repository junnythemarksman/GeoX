//! Offline discovery uses this compiler's own vocabulary and examples.

use std::fs;
use std::path::Path;
use std::process::Command;

use geox::diagnostics::Code;
use geox::ir::lower;
use geox::manifest::load;
use geox::registry::BUILTINS;
use geox::semantics::check;
use geox::syntax::{format::format, parser::parse};
use serde_json::{json, Value};

use crate::cli::{assert_failure, fresh_directory, geox, geox_json};

fn lookup(args: &[&str]) -> Value {
    let (status, report) = geox_json(args);
    assert_eq!(status, Some(0), "{report}");
    assert_eq!(report["ok"], true);
    assert_eq!(report["diagnostics"], json!([]));
    report
}

#[test]
fn discovery_is_bundled_and_ignores_project_files() {
    let dir = fresh_directory("discovery");
    fs::write(dir.join("geox.toml"), "invalid").unwrap();
    for args in [
        &["agent", "capabilities"][..],
        &["docs", "stage", "summarize"],
        &["docs", "diagnostic", "GX-TYPE-002"],
    ] {
        for json in [false, true] {
            let args = [args, if json { &["--json"] } else { &[][..] }].concat();
            let output = Command::new(env!("CARGO_BIN_EXE_geox"))
                .args(&args)
                .current_dir(&dir)
                .env("GEOX_WORKER", dir.join("missing-worker"))
                .output()
                .unwrap();
            assert!(output.status.success());
            assert!(output.stderr.is_empty());
            assert!(!output.stdout.is_empty());
            assert_eq!(output.stdout, geox(&args).stdout);
        }
    }
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
}

#[test]
fn index_matches_this_build_and_distinguishes_command_effects() {
    let report = lookup(&["--json", "agent", "capabilities"]);
    let index = &report["capabilities"];
    assert_eq!(index["schema_version"], 1);
    let versions = lookup(&["--version", "--json"]);
    for key in ["compiler", "language", "ir", "diagnostics"] {
        assert_eq!(index[key], versions["versions"][key]);
    }
    let builtins = index["builtins"].as_array().unwrap();
    assert_eq!(builtins.len(), BUILTINS.len());
    for (entry, builtin) in builtins.iter().zip(BUILTINS) {
        assert_eq!(
            entry,
            &json!({
                "name": builtin.name,
                "operator_id": builtin.operator_id,
                "signature": builtin.signature(),
                "aggregate": builtin.aggregate,
                "effects": builtin.effects,
            })
        );
    }
    let commands = index["commands"].as_array().unwrap();
    let help = lookup(&["--help", "--json"]);
    let implemented = help["help"]
        .as_str()
        .unwrap()
        .split_once("Planned commands")
        .unwrap()
        .0;
    for command in commands {
        let usage = command["usage"].as_str().unwrap();
        let documented = match usage {
            "fmt --check <file>" | "fmt <file>" => "fmt [--check] <file>",
            _ => usage,
        };
        assert!(implemented.contains(documented), "{usage}");
        let expected = match usage {
            "fmt --check <file>" => json!(["source_read"]),
            "fmt <file>" => json!(["source_read", "source_write"]),
            "schema <dataset>" => json!(["manifest_read"]),
            "check <file>" | "plan <file>" | "agent review <file>" => {
                json!(["source_read", "manifest_read"])
            }
            "preview <file> --limit <rows>" => json!([
                "source_read",
                "manifest_read",
                "worker",
                "dataset_read",
                "rows_stdout"
            ]),
            "run <file> --output <path>" => json!([
                "source_read",
                "manifest_read",
                "worker",
                "dataset_read",
                "output_write"
            ]),
            _ => json!([]),
        };
        assert_eq!(command["effects"], expected, "{usage}");
    }
    assert_eq!(commands.len(), 16);
}

#[test]
fn every_stage_has_a_canonical_checked_example_without_unspecified_behavior() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = load(&root.join("fixtures/first-run/geox.toml")).unwrap();
    let index = lookup(&["agent", "capabilities", "--json"]);
    let stages = &index["capabilities"]["stages"];
    assert_eq!(
        stages,
        &json!([
            "from",
            "filter",
            "derive",
            "spatial_join",
            "select",
            "summarize",
            "sort"
        ])
    );
    for name in stages.as_array().unwrap() {
        let name = name.as_str().unwrap();
        let report = lookup(&["docs", "stage", name, "--json"]);
        let docs = &report["docs"];
        assert_eq!(docs["schema_version"], 1);
        let stage = &docs["stage"];
        assert_eq!(stage["name"], name);
        assert!(stage["syntax"].as_str().unwrap().contains(name));
        assert!(!stage["rules"].as_array().unwrap().is_empty());
        let examples = stage["examples"].as_array().unwrap();
        assert!(!examples.is_empty());
        for example in examples {
            let source = example.as_str().unwrap();
            assert!(source.contains(name));
            let file = "example.geox";
            assert_eq!(format(source, file).unwrap(), source);
            let syntax = parse(source, file).unwrap();
            let program = check(&syntax, &manifest, file).unwrap();
            let ir = lower(&program, &manifest, file).unwrap();
            assert!(
                ir.nodes.iter().all(|n| n.unspecified.is_empty()),
                "{source}"
            );
        }
    }
}

#[test]
fn every_diagnostic_matches_the_catalog() {
    let index = lookup(&["agent", "capabilities", "--json"]);
    let codes = &index["capabilities"]["diagnostic_codes"];
    assert_eq!(codes, &json!(Code::ALL.map(Code::as_str).as_slice()));
    for code in Code::ALL {
        let report = lookup(&["docs", "diagnostic", code.as_str(), "--json"]);
        let docs = &report["docs"];
        assert_eq!(docs["schema_version"], 1);
        let item = &docs["diagnostic"];
        assert_eq!(item["code"], code.as_str());
        assert_eq!(item["phase"], json!(code.phase()));
        assert_eq!(item["exit_code"], code.exit_code() as u8);
        for field in ["condition", "guidance"] {
            assert!(!item[field].as_str().unwrap().is_empty());
        }
    }
}

#[test]
fn unknown_topics_and_usage_fail_distinctly() {
    for args in [
        &["docs", "stage", "Sort", "--json"][..],
        &["docs", "diagnostic", "gx-type-002", "--json"],
        &["--json", "docs", "diagnostic", "--", "GX-NONE-999"],
    ] {
        let report = assert_failure(args, 3, "GX-DOCS-001");
        assert!(report.get("docs").is_none());
    }
    for args in [
        &["agent", "capabilities", "extra", "--json"][..],
        &["docs", "stage", "--json"],
        &["docs", "diagnostic", "--unknown", "--json"],
    ] {
        assert_failure(args, 2, "GX-CLI-001");
    }
}
