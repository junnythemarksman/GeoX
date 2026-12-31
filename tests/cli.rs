//! Behavior of the built `geox` executable.

use std::process::{Command, Output};

use serde_json::{json, Value};

const UNIMPLEMENTED: [&str; 14] = [
    "init", "doctor", "docs", "schema", "fmt", "check", "lint", "plan", "test", "preview", "run",
    "explain", "agent", "mcp",
];

fn geox(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_geox"))
        .args(args)
        .output()
        .unwrap()
}

/// Runs a JSON-mode command. Parsing fails unless stdout is exactly one value.
fn geox_json(args: &[&str]) -> (Option<i32>, Value) {
    let output = geox(args);
    assert!(output.stderr.is_empty(), "{args:?} wrote to stderr");
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["schema_version"], 1);
    (output.status.code(), report)
}

fn assert_failure(args: &[&str], exit: i32, code: &str) -> Value {
    let (status, report) = geox_json(args);
    assert_eq!(status, Some(exit), "{args:?}");
    assert_eq!(report["ok"], false);
    assert_eq!(report["diagnostics"].as_array().unwrap().len(), 1);
    assert_eq!(report["diagnostics"][0]["code"], code, "{args:?}");
    report
}

#[test]
fn version_text() {
    let output = geox(&["--version"]);
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!(
            "geox {}\ndiagnostics protocol: 1\nlanguage: not implemented\nIR: not implemented\n",
            env!("CARGO_PKG_VERSION")
        )
    );
}

#[test]
fn version_json() {
    let (status, report) = geox_json(&["--version", "--json"]);
    assert_eq!(status, Some(0));
    assert_eq!(
        report,
        json!({
            "schema_version": 1,
            "ok": true,
            "diagnostics": [],
            "versions": {
                "compiler": env!("CARGO_PKG_VERSION"),
                "diagnostics": 1,
                "language": null,
                "ir": null
            }
        })
    );
}

#[test]
fn help_lists_every_command_as_unimplemented() {
    let output = geox(&["--help"]);
    assert_eq!(output.status.code(), Some(0));
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains("not implemented"));
    for command in UNIMPLEMENTED {
        assert!(help.contains(command), "{command}");
    }

    let (status, report) = geox_json(&["--json", "--help"]);
    assert_eq!(status, Some(0));
    assert_eq!(report["help"], help.trim_end());
}

#[test]
fn unimplemented_commands_exit_3() {
    for command in UNIMPLEMENTED {
        let report = assert_failure(&[command, "main.geox", "--json"], 3, "GX-CLI-002");
        assert_eq!(
            report["diagnostics"][0]["actual"],
            json!({"command": command})
        );
    }
    assert_failure(&["--json", "check", "main.geox"], 3, "GX-CLI-002");
}

#[test]
fn unimplemented_run_writes_no_output() {
    let output = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("unimplemented-run.json");
    std::fs::write(&output, "prior").unwrap();
    let path = output.to_str().unwrap();
    assert_failure(
        &["run", "main.geox", "--output", path, "--json"],
        3,
        "GX-CLI-002",
    );
    assert_eq!(std::fs::read_to_string(&output).unwrap(), "prior");
}

#[test]
fn usage_errors_exit_2() {
    for args in [
        &["--json"][..],
        &["compile", "--json"],
        &["--verbose", "--json"],
        &["--version", "extra", "--json"],
    ] {
        assert_failure(args, 2, "GX-CLI-001");
    }
}

#[test]
fn text_mode_sends_diagnostics_to_stderr() {
    for (args, exit, code) in [
        (&["check", "main.geox"][..], 3, "error[GX-CLI-002]"),
        (&[], 2, "error[GX-CLI-001]"),
        // After `--`, `--json` is an operand and not the option.
        (&["check", "--", "--json"], 3, "error[GX-CLI-002]"),
    ] {
        let output = geox(args);
        assert_eq!(output.status.code(), Some(exit), "{args:?}");
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8(output.stderr).unwrap().starts_with(code));
    }
}

#[cfg(unix)]
#[test]
fn non_utf8_argument_is_a_usage_error() {
    use std::os::unix::ffi::OsStrExt;
    let output = Command::new(env!("CARGO_BIN_EXE_geox"))
        .arg(std::ffi::OsStr::from_bytes(b"\xff"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
}

#[cfg(target_os = "linux")]
#[test]
fn failed_stdout_write_exits_1() {
    let full = std::fs::File::create("/dev/full").unwrap();
    let status = Command::new(env!("CARGO_BIN_EXE_geox"))
        .arg("--version")
        .stdout(full)
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(1));
}
