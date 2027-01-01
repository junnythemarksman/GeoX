//! Exercise the production launcher directly through the CLI, independently
//! of the SQL engine's own access controls.
#![cfg(all(
    target_os = "linux",
    target_arch = "x86_64",
    target_pointer_width = "64"
))]

use std::ffi::CString;
use std::fs::{self, File};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const INPUT: &[u8] = b"probe\napproved\n";

// Use a standalone Rust binary because libtest itself launches threads.
// Neither the test nor the worker requires DuckDB.
fn fixture(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("out")).unwrap();
    let root = root.canonicalize().unwrap();
    let manifest = include_str!("../fixtures/first-run/geox.toml").replace(
        "lon = \"Float64?\"\nlat = \"Float64?\"",
        "probe = \"String\"",
    );
    fs::write(root.join("geox.toml"), manifest).unwrap();
    fs::write(root.join("main.geox"), "from pings\n").unwrap();
    fs::write(root.join("pings.csv"), INPUT).unwrap();
    let sibling = root.join("private.txt");
    fs::write(&sibling, "unrelated fixture").unwrap();
    let status = Command::new("rustc")
        .args(["--edition=2021", "tests/support/isolated_worker.rs", "-o"])
        .arg(root.join("probe"))
        .env("GEOX_TEST_SIBLING", sibling)
        .env("GEOX_TEST_GEOS", geox::spatial::GEOS_C)
        .env("GEOX_TEST_INPUT_HASH", geox::digest::bytes(INPUT))
        .env(
            "GEOX_TEST_CGROUP",
            format!("/proc/{}/cgroup", std::process::id()),
        )
        .status()
        .unwrap();
    assert!(status.success());
    root
}

fn cli(root: &Path, args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_geox"));
    command
        .current_dir(root)
        .env("GEOX_WORKER", root.join("probe"))
        .env("GEOX_TEST_SENTINEL", "must stay in the parent")
        .args(args)
        .arg("--json");
    command
}

#[test]
fn run_and_preview_restrict_the_configured_worker() {
    let root = fixture("sandbox-probe");
    for args in [
        ["preview", "main.geox", "--limit", "1"],
        ["run", "main.geox", "--output", "out/result.json"],
    ] {
        let mut command = cli(&root, &args);
        let sibling = File::open(root.join("private.txt")).unwrap();
        // SAFETY: dup2 is async-signal-safe. Holding the File in this
        // closure keeps its descriptor live until the child is started.
        unsafe {
            command.pre_exec(move || {
                if libc::dup2(sibling.as_raw_fd(), 77) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let output = command.output().unwrap();
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(output.status.success(), "{args:?}: {report}");
        assert!(output.stderr.is_empty());
        let rows = if args[0] == "preview" {
            report["preview"]["rows"].clone()
        } else {
            serde_json::from_slice(&fs::read(root.join("out/result.json")).unwrap()).unwrap()
        };
        assert_eq!(rows, json!([{"probe": "ok"}]), "{args:?}");
        assert!(!root.join("private.txt.new").exists());
        assert_eq!(fs::read(root.join("pings.csv")).unwrap(), INPUT);
    }
}

#[test]
fn only_the_polygon_scan_grants_access_to_geos() {
    // The test worker checks library access without reading Parquet or
    // requiring GEOS to be installed. Only a scalar leaves the query.
    let root = fixture("sandbox-geometry");
    let manifest = fs::read_to_string(root.join("geox.toml"))
        .unwrap()
        .replace("\"csv\"", "\"parquet\"");
    fs::write(root.join("main.geox"), "from pings |> select probe\n").unwrap();
    for kind in ["Point", "Polygon", "MultiPolygon"] {
        fs::write(
            root.join("geox.toml"),
            manifest.replace(
                "[policy]",
                &format!("shape = \"{kind}<OGC:CRS84>\"\n[policy]"),
            ),
        )
        .unwrap();
        let output = cli(&root, &["preview", "main.geox", "--limit", "1"])
            .output()
            .unwrap();
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert!(output.status.success(), "{report}");
        assert_eq!(report["preview"]["rows"], json!([{"probe": "ok"}]));
    }
}

fn watch_input(root: &Path) -> OwnedFd {
    // SAFETY: inotify_init1 takes only a flag and returns a new descriptor.
    let watch = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
    assert!(watch >= 0);
    // SAFETY: watch is a new, valid, owned descriptor.
    let watch = unsafe { OwnedFd::from_raw_fd(watch) };
    let path = CString::new(root.join("pings.csv").as_os_str().as_encoded_bytes()).unwrap();
    // SAFETY: watch and the terminated pathname are live for the call.
    let wd = unsafe { libc::inotify_add_watch(watch.as_raw_fd(), path.as_ptr(), libc::IN_ACCESS) };
    assert!(wd >= 0);
    watch
}

fn input_read(watch: &OwnedFd, timeout_ms: i32) -> bool {
    let mut event = libc::pollfd {
        fd: watch.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: event is one initialized pollfd.
    let ready = unsafe { libc::poll(&mut event, 1, timeout_ms) };
    assert!(ready >= 0);
    ready == 1
}

#[test]
fn replacing_the_input_path_does_not_change_the_approved_descriptor() {
    let root = fixture("sandbox-replacement");
    let watch = watch_input(&root);
    let replacement = root.join("replacement.csv");
    fs::write(&replacement, "probe\nreplaced\n").unwrap();
    let child = cli(&root, &["preview", "main.geox", "--limit", "3"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let ready = input_read(&watch, 4000);
    fs::rename(replacement, root.join("pings.csv")).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(ready, "worker did not read the approved input");
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(output.status.success(), "{report}");
    assert_eq!(report["preview"]["rows"], json!([{"probe": "ok"}]));
}

#[test]
fn the_launcher_keeps_tighter_operator_limits() {
    let root = fixture("sandbox-limits");
    let mut command = cli(&root, &["preview", "main.geox", "--limit", "4"]);
    // SAFETY: only the child about to exec changes its limits. Each rlimit
    // pointer remains valid during the corresponding system call.
    unsafe {
        command.pre_exec(|| {
            for (resource, cap) in [
                (libc::RLIMIT_NOFILE, 128),
                (libc::RLIMIT_FSIZE, 4096),
                (libc::RLIMIT_AS, 1 << 30),
            ] {
                let mut limit = libc::rlimit {
                    rlim_cur: 0,
                    rlim_max: 0,
                };
                if libc::syscall(libc::SYS_getrlimit, resource, &mut limit) < 0 {
                    return Err(io::Error::last_os_error());
                }
                limit.rlim_cur = limit.rlim_cur.min(cap);
                limit.rlim_max = limit.rlim_max.min(cap);
                if libc::syscall(libc::SYS_setrlimit, resource, &limit) < 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    let output = command.output().unwrap();
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(output.status.success(), "{report}");
    assert_eq!(report["preview"]["rows"], json!([{"probe": "ok"}]));
}

#[test]
fn publication_is_private_and_respects_an_inherited_file_size_limit() {
    let root = fixture("sandbox-publication");
    let expected = b"[{\"probe\":\"ok\"}]\n";
    let path = root.join("out/result.json");
    for cap in [expected.len() - 1, expected.len()] {
        let mut command = cli(&root, &["run", "main.geox", "--output", "out/result.json"]);
        // SAFETY: only the child changes its umask and file size limit.
        // The initialized limit is live throughout the system call.
        unsafe {
            command.pre_exec(move || {
                libc::umask(0);
                let limit = libc::rlimit {
                    rlim_cur: cap as u64,
                    rlim_max: cap as u64,
                };
                if libc::syscall(libc::SYS_setrlimit, libc::RLIMIT_FSIZE, &limit) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let output = command.output().unwrap();
        assert!(output.stderr.is_empty());
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        if cap < expected.len() {
            assert_eq!(output.status.code(), Some(5));
            assert_eq!(report["diagnostics"][0]["code"], "GX-RUN-006");
            assert!(report.get("counts").is_none() && report.get("run").is_none());
            assert_eq!(fs::read_dir(root.join("out")).unwrap().count(), 0);
        } else {
            assert!(output.status.success(), "{report}");
            assert_eq!(fs::read(&path).unwrap(), expected);
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        }
    }
}

#[test]
fn a_larger_manifest_limit_cannot_raise_the_run_or_preview_input_cap() {
    let root = fixture("sandbox-input-caps");
    let manifest = root.join("geox.toml");
    let template = fs::read_to_string(&manifest).unwrap();
    fs::write(&manifest, template.replace("10485760", "1073741824")).unwrap();
    for (args, cap) in [
        (["preview", "main.geox", "--limit", "1"], 64_u64 << 20),
        (
            ["run", "main.geox", "--output", "out/result.json"],
            256 << 20,
        ),
    ] {
        // A sparse file lets us check both limits without reading the data.
        File::create(root.join("pings.csv"))
            .unwrap()
            .set_len(cap + 1)
            .unwrap();
        let watch = watch_input(&root);
        let output = cli(&root, &args).output().unwrap();
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        let diagnostic = &report["diagnostics"][0];
        assert_eq!(output.status.code(), Some(6), "{report}");
        assert_eq!(diagnostic["code"], "GX-POLICY-002");
        assert_eq!(diagnostic["expected"]["max_input_bytes"], cap);
        assert_eq!(diagnostic["actual"]["bytes"], cap + 1);
        assert!(!input_read(&watch, 0));
        assert!(output.stderr.is_empty());
        for field in ["preview", "run", "counts"] {
            assert!(report.get(field).is_none());
        }
        assert_eq!(fs::read_dir(root.join("out")).unwrap().count(), 0);
    }
}

#[test]
fn snapshot_size_is_inclusive_and_timeout_suppresses_the_result() {
    let root = fixture("sandbox-boundaries");
    let manifest = root.join("geox.toml");
    let template = fs::read_to_string(&manifest).unwrap();
    for (limit, expected) in [
        (INPUT.len() - 1, Some("GX-POLICY-002")),
        (INPUT.len(), None),
    ] {
        fs::write(&manifest, template.replace("10485760", &limit.to_string())).unwrap();
        let watch = watch_input(&root);
        let output = cli(&root, &["preview", "main.geox", "--limit", "1"])
            .output()
            .unwrap();
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(input_read(&watch, 0), expected.is_none(), "{report}");
        if let Some(code) = expected {
            assert_eq!(output.status.code(), Some(6));
            assert_eq!(report["diagnostics"][0]["code"], code);
        } else {
            assert!(output.status.success(), "{report}");
            assert_eq!(report["preview"]["rows"], json!([{"probe": "ok"}]));
        }
    }
    fs::write(
        &manifest,
        template.replace("timeout_ms = 10000", "timeout_ms = 200"),
    )
    .unwrap();
    let start = Instant::now();
    let output = cli(&root, &["preview", "main.geox", "--limit", "2"])
        .output()
        .unwrap();
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(6), "{report}");
    assert_eq!(report["diagnostics"][0]["code"], "GX-RUN-004");
    assert!(report.get("preview").is_none());
    assert!(start.elapsed() < Duration::from_secs(4));
}

#[test]
fn killing_the_cli_terminates_the_waiting_worker() {
    let root = fixture("sandbox-parent-death");
    let watch = watch_input(&root);
    // Adopt the helper when the CLI exits so it can be reaped in this test.
    // SAFETY: this Linux operation takes only scalar arguments.
    let result = unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) };
    assert_eq!(result, 0);
    let mut parent = cli(&root, &["preview", "main.geox", "--limit", "2"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let pid = parent.id();
    let ready = input_read(&watch, 4000);
    let children = fs::read_to_string(format!("/proc/{pid}/task/{pid}/children"));
    let _ = parent.kill();
    parent.wait().unwrap();
    assert!(ready, "worker did not read the approved input");
    let worker: i32 = children.unwrap().trim().parse().unwrap();
    let start = Instant::now();
    loop {
        let mut status = 0;
        // SAFETY: the status pointer is writable. Wait only for our helper.
        let ended = unsafe { libc::waitpid(worker, &mut status, libc::WNOHANG) };
        assert!(ended >= 0, "{}", io::Error::last_os_error());
        if ended == worker {
            assert!(libc::WIFSIGNALED(status));
            assert_eq!(libc::WTERMSIG(status), libc::SIGKILL);
            break;
        }
        if start.elapsed() >= Duration::from_secs(3) {
            // SAFETY: waitpid just confirmed this PID is our live child.
            unsafe {
                libc::kill(worker, libc::SIGKILL);
                libc::waitpid(worker, &mut status, 0);
            }
            panic!("the worker outlived the CLI");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

// Simulate an unavailable kernel operation for this invocation only. The
// process running the test keeps its normal policy.
fn fail_syscall(command: &mut Command, syscall: libc::c_long, errno: i32) {
    let instruction = |code: u32, jf, k| libc::sock_filter {
        code: code as u16,
        jt: 0,
        jf,
        k,
    };
    let mut instructions = [
        // seccomp_data.nr
        instruction(libc::BPF_LD | libc::BPF_W | libc::BPF_ABS, 0, 0),
        instruction(
            libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K,
            1,
            syscall as u32,
        ),
        instruction(
            libc::BPF_RET | libc::BPF_K,
            0,
            libc::SECCOMP_RET_ERRNO | errno as u32,
        ),
        instruction(libc::BPF_RET | libc::BPF_K, 0, libc::SECCOMP_RET_ALLOW),
    ];
    // SAFETY: the child only makes prctl calls before exec. The filter array
    // remains live for the kernel to copy and contains no borrowed pointers.
    unsafe {
        command.pre_exec(move || {
            let program = libc::sock_fprog {
                len: instructions.len() as u16,
                filter: instructions.as_mut_ptr(),
            };
            if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) < 0
                || libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER, &program) < 0
            {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

#[test]
fn unavailable_isolation_never_falls_back_or_reads_the_input() {
    let root = fixture("sandbox-unavailable");
    let watch = watch_input(&root);
    let prior = root.join("out/prior.json");
    fs::write(&prior, "prior").unwrap();
    for (syscall, errno) in [
        (libc::SYS_openat2, libc::ENOSYS),
        (libc::SYS_landlock_create_ruleset, libc::ENOSYS),
        (libc::SYS_landlock_add_rule, libc::EPERM),
        (libc::SYS_landlock_restrict_self, libc::EPERM),
        // Runtime metadata and the sealed copy are both mandatory.
        (libc::SYS_fstatfs, libc::EPERM),
        (libc::SYS_memfd_create, libc::ENOSYS),
        (libc::SYS_setrlimit, libc::EPERM),
        (libc::SYS_close_range, libc::ENOSYS),
        (libc::SYS_seccomp, libc::EPERM),
    ] {
        for args in [
            &["check", "main.geox"][..],
            &["plan", "main.geox"],
            &["preview", "main.geox", "--limit", "1"],
            &["run", "main.geox", "--output", "out/result.json"],
        ] {
            let mut command = cli(&root, args);
            fail_syscall(&mut command, syscall, errno);
            let output = command.output().unwrap();
            let report: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert!(output.stderr.is_empty());
            if matches!(args[0], "plan" | "check") {
                assert!(output.status.success(), "{args:?}: {report}");
            } else {
                assert_eq!(output.status.code(), Some(3), "{args:?}: {report}");
                assert_eq!(report["diagnostics"][0]["code"], "GX-RUN-002");
                for field in ["preview", "run", "counts"] {
                    assert!(report.get(field).is_none());
                }
            }
            assert!(!input_read(&watch, 0), "{args:?}: input was read");
            assert_eq!(fs::read_to_string(&prior).unwrap(), "prior");
            assert_eq!(fs::read_dir(root.join("out")).unwrap().count(), 1);
        }
    }
}

#[test]
fn only_nested_manifest_targets_require_openat2_for_static_checks() {
    use std::os::unix::fs::symlink;

    let root = fixture("sandbox-manifest-link");
    let path = root.join("geox.toml");
    let direct = root.join("current.toml");
    fs::rename(&path, &direct).unwrap();
    fs::copy(&direct, root.join("out/current.toml")).unwrap();
    for (target, nested) in [("current.toml", false), ("out/current.toml", true)] {
        symlink(target, &path).unwrap();
        for action in ["check", "plan"] {
            let mut command = cli(&root, &[action, "main.geox"]);
            fail_syscall(&mut command, libc::SYS_openat2, libc::ENOSYS);
            let output = command.output().unwrap();
            let report: Value = serde_json::from_slice(&output.stdout).unwrap();
            if nested {
                assert_eq!(output.status.code(), Some(2), "{report}");
                assert_eq!(report["diagnostics"][0]["code"], "GX-MANIFEST-001");
            } else {
                assert!(output.status.success(), "{report}");
            }
        }
        fs::remove_file(&path).unwrap();
    }
}
