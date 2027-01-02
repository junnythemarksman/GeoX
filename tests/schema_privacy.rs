//! Check schema discovery against synthetic files and untrusted manifest text.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};

const MANIFEST: &str = include_str!("../fixtures/first-run/geox.toml");

fn project(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("schema_hidden_{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir(&dir).unwrap();
    dir.canonicalize().unwrap()
}

fn inspect(dir: &Path, exit: i32) -> Value {
    let mut command = Command::new(env!("CARGO_BIN_EXE_geox"));
    command
        .current_dir(dir)
        .env("GEOX_WORKER", dir.join("hidden_data/worker"))
        .args(["schema", "pings"]);
    let text = command.output().unwrap();
    let json = command.arg("--json").output().unwrap();
    for output in [&text, &json] {
        assert_eq!(output.status.code(), Some(exit));
        for stream in [&output.stdout, &output.stderr] {
            let content = std::str::from_utf8(stream).unwrap();
            assert!(!content.contains("hidden_"));
            assert!(!content.contains("-987654"));
            assert!(!content.contains('\x1b'));
        }
    }
    assert!(json.stderr.is_empty());
    let report: Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(report.get("schema").is_some(), exit == 0);
    report
}

#[test]
fn errors_in_unselected_datasets_and_policy_keep_only_safe_locations() {
    let dir = project("errors");
    let mut manifest = MANIFEST.replace("timeout_ms = 10000", "timeout_ms = -987654");
    manifest.push_str(
        r#"
# 日本語
[datasets.hidden_other]
path = "hidden_data/other"
schema = { "hidden_\u001b[31m" = "hidden_value", hidden_flag = false }
"#,
    );
    fs::write(dir.join("geox.toml"), &manifest).unwrap();
    let result = inspect(&dir, 2);
    let errors = result["diagnostics"].as_array().unwrap();
    let expected = [
        ("GX-MANIFEST-007", "-987654"),
        ("GX-MANIFEST-004", "hidden_other"),
        ("GX-MANIFEST-008", r#""hidden_\u001b[31m""#),
        ("GX-MANIFEST-006", r#""hidden_value""#),
        ("GX-MANIFEST-005", "false"),
    ];
    assert_eq!(errors.len(), expected.len());
    for (error, (code, token)) in errors.iter().zip(expected) {
        let start = manifest.rfind(token).unwrap();
        assert_eq!(error["code"], code);
        assert_eq!(
            error["span"],
            json!({"file": "geox.toml", "start": start, "end": start + token.len()})
        );
        for field in ["hint", "actual", "expected"] {
            assert_eq!(error[field], Value::Null);
        }
    }
}

#[cfg(unix)]
#[test]
fn rejects_links_outside_the_project_without_disclosing_paths() {
    use std::os::unix::fs::symlink;

    let base = project("links");
    let dir = base.join("project");
    fs::create_dir(&dir).unwrap();
    fs::write(base.join("hidden_config"), MANIFEST).unwrap();
    let config = dir.join("geox.toml");
    symlink("../hidden_config", &config).unwrap();
    assert_eq!(
        inspect(&dir, 2)["diagnostics"][0]["code"],
        "GX-MANIFEST-001"
    );

    fs::remove_file(&config).unwrap();
    fs::write(
        &config,
        MANIFEST.replace("pings.csv", "hidden_link/pings.csv"),
    )
    .unwrap();
    symlink("../hidden_missing", dir.join("hidden_link")).unwrap();
    assert_eq!(
        inspect(&dir, 2)["diagnostics"][0]["code"],
        "GX-MANIFEST-009"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn schema_never_opens_the_dataset_or_worker() {
    use std::ffi::CString;
    use std::io::{ErrorKind, Read};
    use std::os::fd::FromRawFd;
    use std::os::unix::fs::{symlink, PermissionsExt};

    let dir = project("opens");
    fs::write(dir.join("geox.toml"), MANIFEST).unwrap();
    let data = dir.join("hidden_data");
    fs::create_dir(&data).unwrap();
    let file = data.join("hidden_rows");
    fs::write(&file, "hidden_value\n").unwrap();
    symlink(&file, dir.join("pings.csv")).unwrap();
    let worker = data.join("worker");
    fs::write(&worker, "#!/bin/sh\nexit 1\n").unwrap();
    fs::set_permissions(&worker, fs::Permissions::from_mode(0o755)).unwrap();

    // A nonblocking watch also detects an open followed by an ignored error.
    let path = CString::new(data.as_os_str().as_encoded_bytes()).unwrap();
    // SAFETY: inotify_init1 takes only flags.
    let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
    assert!(fd >= 0);
    // SAFETY: the new descriptor is owned only by this File.
    let mut events = unsafe { fs::File::from_raw_fd(fd) };
    // SAFETY: the descriptor and NUL-terminated path are live for the call.
    assert!(unsafe { libc::inotify_add_watch(fd, path.as_ptr(), libc::IN_OPEN) } >= 0);
    let report = inspect(&dir, 0);
    fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
    assert_eq!(inspect(&dir, 0), report);
    assert_eq!(
        events.read(&mut [0; 4096]).unwrap_err().kind(),
        ErrorKind::WouldBlock
    );
    // Confirm the watch detects an open of a file under this directory.
    fs::File::open(&worker).unwrap();
    assert!(events.read(&mut [0; 4096]).unwrap() > 0);
}
