//! Behavior of the built `geox` executable.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{json, Value};

const UNIMPLEMENTED: [&str; 6] = ["init", "doctor", "lint", "test", "explain", "mcp"];

pub fn geox(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_geox"))
        .args(args)
        .output()
        .unwrap()
}

/// Runs a JSON-mode command. Parsing fails unless stdout is exactly one value.
pub fn geox_json(args: &[&str]) -> (Option<i32>, Value) {
    let output = geox(args);
    assert!(output.stderr.is_empty(), "{args:?} wrote to stderr");
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["schema_version"], 1);
    (output.status.code(), report)
}

pub fn assert_failure(args: &[&str], exit: i32, code: &str) -> Value {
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
            "locyx {}\ndiagnostics protocol: 1\nlanguage: 0.1\nIR: 5\n",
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
                "language": "0.1",
                "ir": 5
            }
        })
    );
}

#[test]
fn help_lists_every_command() {
    let output = geox(&["--help"]);
    assert_eq!(output.status.code(), Some(0));
    let help = String::from_utf8(output.stdout).unwrap();
    let (implemented, planned) = help.split_once("not implemented").unwrap();
    assert!(implemented.contains("check <file>"));
    for usage in [
        "schema <dataset>",
        "fmt [--check] <file>",
        "plan <file>",
        "preview <file> --limit <rows>",
        "run <file> --output <path>",
        "docs search <query>",
        "docs show <name>",
        "docs stage <name>",
        "docs diagnostic <code>",
        "agent skill",
        "agent capabilities",
        "agent review <file>",
    ] {
        assert!(implemented.contains(usage), "{usage}");
    }
    for format in [
        "JSON array",
        ".geojson",
        "GeoJSON FeatureCollection",
        ".parquet",
        ".geoparquet",
        "GeoParquet",
    ] {
        assert!(implemented.contains(format), "{format}");
    }
    for command in UNIMPLEMENTED {
        assert!(planned.contains(command), "{command}");
    }

    let (status, report) = geox_json(&["--json", "--help"]);
    assert_eq!(status, Some(0));
    assert_eq!(report["help"], help.trim_end());
}

#[test]
fn agent_skill_is_bundled_with_the_cli() {
    let directory = fresh_directory("agent-skill");
    let invoke = |args: &[&str]| {
        let output = Command::new(env!("CARGO_BIN_EXE_geox"))
            .current_dir(&directory)
            .env("GEOX_WORKER", directory.join("missing-worker"))
            .args(args)
            .output()
            .unwrap();
        assert!(output.status.success());
        assert!(output.stderr.is_empty());
        String::from_utf8(output.stdout).unwrap()
    };
    let path = "skills/geox/SKILL.md";
    let markdown = include_str!("../../skills/geox/SKILL.md");
    let text = invoke(&["agent", "skill"]);
    assert!(text.contains(path));
    assert!(text.ends_with(markdown));
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 0);

    // A project cannot substitute its own instructions for the bundled ones.
    fs::create_dir_all(directory.join("skills/geox")).unwrap();
    fs::write(directory.join(path), "unrelated local file").unwrap();
    let report: Value = serde_json::from_str(&invoke(&["--json", "agent", "skill"])).unwrap();
    assert_eq!(
        report,
        json!({
            "schema_version": 1,
            "ok": true,
            "diagnostics": [],
            "skill": {
                "schema_version": 1,
                "compiler": env!("CARGO_PKG_VERSION"),
                "language": geox::manifest::LANGUAGE_VERSION,
                "path": path,
                "markdown": markdown,
            }
        })
    );
    let (_, docs) = geox_json(&["docs", "show", "count", "--json"]);
    let example = docs["docs"]["builtin"]["examples"][0].as_str().unwrap();
    assert_eq!(example, include_str!("../../fixtures/first-run/main.geox"));
    assert!(markdown.contains(example));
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
    assert_failure(&["--json", "lint", "main.geox"], 3, "GX-CLI-002");
}

#[test]
fn usage_errors_exit_2() {
    for args in [
        &["--json"][..],
        &["compile", "--json"],
        &["--verbose", "--json"],
        &["--version", "extra", "--json"],
        &["agent", "--json"],
        &["agent", "unknown", "--json"],
        &["agent", "skill", "extra", "--json"],
        &["agent", "capabilities", "extra", "--json"],
        &["agent", "review", "--json"],
        &["agent", "review", "a.geox", "b.geox", "--json"],
        &["schema", "--json"],
        &["schema", " ", "--json"],
        &["schema", "pings", "extra", "--json"],
        &["schema", "--unknown", "--json"],
        &["fmt", "--json"],
        &["fmt", "a.geox", "b.geox", "--json"],
        &["fmt", "--write", "a.geox", "--json"],
        &["--check", "fmt", "a.geox", "--json"],
        &["check", "--json"],
        &["check", "a.geox", "b.geox", "--json"],
        &["check", "--check", "a.geox", "--json"],
        &["plan", "--json"],
        &["plan", "a.geox", "b.geox", "--json"],
        &["plan", "--check", "a.geox", "--json"],
    ] {
        assert_failure(args, 2, "GX-CLI-001");
    }
}

#[test]
fn text_mode_sends_diagnostics_to_stderr() {
    for (args, exit, code) in [
        (&["lint", "main.geox"][..], 3, "error[GX-CLI-002]"),
        (&[], 2, "error[GX-CLI-001]"),
        // After `--`, `--json` is an operand and not the option.
        (&["lint", "--", "--json"], 3, "error[GX-CLI-002]"),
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

/// A new empty directory for one test.
pub fn fresh_directory(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&path);
    fs::create_dir(&path).unwrap();
    path
}

const MESSY: &str = "from a|>sort b";
const CANONICAL: &str = "from a\n|> sort b\n";

#[test]
fn fmt_rewrites_a_file_once() {
    let directory = fresh_directory("fmt-rewrites");
    let path = directory.join("main.geox");
    let file = path.to_str().unwrap();
    fs::write(&path, MESSY).unwrap();

    for changed in [true, false] {
        let (status, report) = geox_json(&["fmt", file, "--json"]);
        assert_eq!(status, Some(0));
        assert_eq!(
            report,
            json!({
                "schema_version": 1,
                "ok": true,
                "diagnostics": [],
                "fmt": {"file": file, "changed": changed}
            })
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), CANONICAL);
    }
    let output = geox(&["fmt", "--check", file]);
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    // No temporary file is left.
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
}

#[test]
fn fmt_check_reports_and_never_writes() {
    let path = fresh_directory("fmt-check").join("main.geox");
    let file = path.to_str().unwrap();
    fs::write(&path, MESSY).unwrap();
    for args in [
        ["fmt", "--check", file, "--json"],
        ["--json", "fmt", file, "--check"],
    ] {
        let report = assert_failure(&args, 2, "GX-FMT-001");
        assert_eq!(
            report["diagnostics"][0]["span"],
            json!({"file": file, "start": 0, "end": MESSY.len()})
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), MESSY);
    }
}

#[test]
fn fmt_leaves_a_malformed_file_unchanged() {
    let path = fresh_directory("fmt-malformed").join("main.geox");
    let file = path.to_str().unwrap();
    for (bytes, start, end) in [
        (&b"from a|>sort by"[..], 13, 15),
        (b"from a # \xff\n", 9, 10),
        (b"", 0, 0),
    ] {
        fs::write(&path, bytes).unwrap();
        for args in [
            &["fmt", file, "--json"][..],
            &["fmt", "--check", file, "--json"],
        ] {
            let report = assert_failure(args, 2, "GX-PARSE-001");
            assert_eq!(
                report["diagnostics"][0]["span"],
                json!({"file": file, "start": start, "end": end})
            );
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
    }
}

#[test]
fn fmt_reports_an_unreadable_file() {
    let directory = fresh_directory("fmt-unreadable");
    for path in [directory.join("missing.geox"), directory] {
        let file = path.to_str().unwrap();
        assert_failure(&["fmt", file, "--json"], 2, "GX-CLI-003");
    }
    #[cfg(target_os = "linux")]
    assert_failure(&["fmt", "/dev/zero", "--json"], 2, "GX-CLI-003");
}

#[test]
fn fmt_takes_a_file_name_that_looks_like_an_option() {
    let directory = fresh_directory("fmt-dashes");
    fs::write(directory.join("--json"), MESSY).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_geox"))
        .args(["fmt", "--", "--json"])
        .current_dir(&directory)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stdout.starts_with(b"`--json` is now"));
    let written = fs::read_to_string(directory.join("--json")).unwrap();
    assert_eq!(written, CANONICAL);
}

#[cfg(unix)]
#[test]
fn fmt_keeps_permissions_and_symbolic_links() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let directory = fresh_directory("fmt-link");
    let target = directory.join("target.geox");
    let link = directory.join("link.geox");
    fs::write(&target, MESSY).unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o754)).unwrap();
    symlink("target.geox", &link).unwrap();

    let (status, _) = geox_json(&["fmt", link.to_str().unwrap(), "--json"]);
    assert_eq!(status, Some(0));
    assert_eq!(fs::read_link(&link).unwrap(), Path::new("target.geox"));
    assert_eq!(fs::read_to_string(&target).unwrap(), CANONICAL);
    let mode = fs::metadata(&target).unwrap().permissions().mode();
    assert_eq!(mode & 0o7777, 0o754);
}

/// The superuser may write anywhere, so the test shows nothing there.
#[cfg(unix)]
#[test]
fn fmt_respects_a_read_only_file_or_directory() {
    use std::os::unix::fs::PermissionsExt;
    let directory = fresh_directory("fmt-read-only");
    let path = directory.join("main.geox");
    let file = path.to_str().unwrap();
    fs::write(&path, MESSY).unwrap();
    for read_only in [&path, &directory] {
        let before = fs::metadata(read_only).unwrap().permissions();
        fs::set_permissions(read_only, fs::Permissions::from_mode(0o555)).unwrap();
        let is_superuser = fs::OpenOptions::new().write(true).open(&path).is_ok()
            && fs::File::create(directory.join("probe")).is_ok();
        if !is_superuser {
            assert_failure(&["fmt", file, "--json"], 5, "GX-CLI-004");
            assert_eq!(fs::read_to_string(&path).unwrap(), MESSY);
        }
        fs::set_permissions(read_only, before).unwrap();
        if is_superuser {
            return;
        }
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
    }
}

/// A copy of the first-run project without any data file.
pub fn project_without_data(name: &str) -> PathBuf {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/first-run");
    let directory = fresh_directory(name);
    for entry in fs::read_dir(fixtures).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "geox" || e == "toml") {
            fs::copy(&path, directory.join(path.file_name().unwrap())).unwrap();
        }
    }
    directory
}

fn check_json(directory: &Path, file: &str) -> (Option<i32>, Value) {
    compiler_json(directory, "check", file)
}

fn compiler_json(directory: &Path, command: &str, file: &str) -> (Option<i32>, Value) {
    let output = Command::new(env!("CARGO_BIN_EXE_geox"))
        .args([command, file, "--json"])
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(output.stderr.is_empty());
    let report = serde_json::from_slice(&output.stdout).unwrap();
    (output.status.code(), report)
}

#[cfg(unix)]
#[test]
fn implicit_manifest_must_resolve_inside_the_project() {
    use std::os::unix::fs::symlink;

    let base = project_without_data("manifest-link");
    let project = base.join("project");
    fs::create_dir_all(project.join("config")).unwrap();
    fs::copy(base.join("main.geox"), project.join("main.geox")).unwrap();
    symlink("config/current.toml", project.join("geox.toml")).unwrap();
    let target = project.join("config/current.toml");
    // The target is valid TOML and the source matches it. Only the path is wrong.
    symlink("../../geox.toml", &target).unwrap();
    for command in ["check", "plan"] {
        let (status, report) = compiler_json(&project, command, "main.geox");
        assert_eq!(status, Some(2), "{report}");
        assert_eq!(report["diagnostics"][0]["code"], "GX-MANIFEST-001");
        assert_eq!(report["diagnostics"][0]["span"], Value::Null);
        assert!(report.get(command).is_none());
    }

    // Keeping the manifest in a subdirectory must not move the project roots.
    fs::remove_file(&target).unwrap();
    fs::copy(base.join("geox.toml"), target).unwrap();
    assert_eq!(check_json(&project, "main.geox").0, Some(0));
    let (status, report) = compiler_json(&project, "plan", "main.geox");
    assert_eq!(status, Some(0), "{report}");
    assert_eq!(
        report["plan"]["requested_policy"]["read_roots"],
        json!(["."])
    );
}

#[test]
fn check_accepts_the_first_run_program_without_its_data() {
    let directory = project_without_data("check-valid");
    let (status, report) = check_json(&directory, "main.geox");
    assert_eq!(status, Some(0), "{report}");
    assert_eq!(
        report,
        json!({
            "schema_version": 1,
            "ok": true,
            "diagnostics": [],
            "check": {
                "file": "main.geox",
                "dataset": "pings",
                "output": [
                    {"name": "cell", "type": "H3Cell<2>"},
                    {"name": "events", "type": "Int64"}
                ]
            }
        })
    );
    // Opening a pipe that nobody writes to would block forever.
    #[cfg(unix)]
    {
        let made = Command::new("mkfifo")
            .arg(directory.join("pings.csv"))
            .status();
        assert!(made.unwrap().success());
        assert_eq!(check_json(&directory, "main.geox").0, Some(0));
    }
}

#[test]
fn check_rejects_the_invalid_first_run_programs() {
    let directory = project_without_data("check-invalid");
    for (file, code, text) in [
        ("invalid-resolution.geox", "GX-TYPE-001", "16"),
        ("unknown-field.geox", "GX-BIND-001", "lng"),
        ("nullable-input.geox", "GX-TYPE-002", "lon"),
        ("invalid-syntax.geox", "GX-PARSE-001", "|>"),
    ] {
        let (status, report) = check_json(&directory, file);
        assert_eq!(status, Some(2), "{file}");
        let diagnostics = report["diagnostics"].as_array().unwrap();
        assert_eq!(diagnostics.len(), 1, "{report}");
        assert_eq!(diagnostics[0]["code"], code);
        assert_eq!(diagnostics[0]["fixes"], json!([]));
        let span = &diagnostics[0]["span"];
        assert_eq!(span["file"], file);
        let source = fs::read_to_string(directory.join(file)).unwrap();
        let offset = |key: &str| usize::try_from(span[key].as_u64().unwrap()).unwrap();
        assert_eq!(&source[offset("start")..offset("end")], text, "{file}");
    }
}

#[test]
fn check_needs_a_source_file_and_a_manifest() {
    let directory = project_without_data("check-missing");
    for (file, code) in [
        ("missing.geox", "GX-CLI-003"),
        ("main.geox", "GX-MANIFEST-001"),
    ] {
        let _ = fs::remove_file(directory.join("geox.toml"));
        let (status, report) = check_json(&directory, file);
        assert_eq!(status, Some(2));
        assert_eq!(report["diagnostics"][0]["code"], code);
    }
}
