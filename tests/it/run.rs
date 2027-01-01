//! Run and preview through the production sandbox using a synthetic Rust worker.
#![cfg(all(
    target_os = "linux",
    target_arch = "x86_64",
    target_pointer_width = "64"
))]
#![expect(
    clippy::result_large_err,
    reason = "the tests return the errors of the library"
)]

use std::ffi::OsStr;
use std::fs;
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use geox::diagnostics::{Diagnostic, Span};
use geox::ir::Unspecified;
use geox::job::{Column, ColumnType, OutputColumn, Query};
use geox::manifest::{load, Manifest};
use geox::run::{find_worker, refused, Counts, Run, MAX_REPLY_BYTES, MEMORY_LIMIT_BYTES};
use geox::sql::Refusal;
use serde_json::{json, Value};

use crate::cli::{assert_failure, fresh_directory, project_without_data};

#[cfg(target_os = "linux")]
mod cancel;
mod path_resolution;
mod worker;
use worker::{child_of, during, wait_for_read, watch, worker};

const PRIOR: &str = "prior result";

/// A successful reply that fits [`query`].
const DONE: &str = r#"{"Done":{"rows":[[2,"a"]],"input_rows":3,"processed_rows":2,"groups":1}}"#;

fn replies(reply: &str) -> String {
    let mut reply: Value = serde_json::from_str(reply).unwrap();
    if let Some(done) = reply.get_mut("Done") {
        let input = include_bytes!("../../fixtures/first-run/pings.csv");
        if done.get("output_rows").is_none() {
            done["output_rows"] = json!(done["rows"].as_array().unwrap().len());
        }
        done["provenance"] = json!({
            "input_bytes": input.len(), "input_hash": geox::digest::bytes(input),
            "worker": "0.1.0-dev", "duckdb": "v2.0.1", "h3o": "0.12.0"
        });
    }
    reply.to_string()
}

/// A test directory with a `project` that has a dataset and a prior result.
struct Project {
    directory: PathBuf,
    root: PathBuf,
}

impl Project {
    fn new(name: &str) -> Self {
        let directory = fresh_directory(name).canonicalize().unwrap();
        let root = directory.join("project");
        fs::create_dir_all(root.join("out")).unwrap();
        fs::create_dir(root.join("data")).unwrap();
        fs::write(root.join("data/pings.csv"), "lon,lat\n1,2\n").unwrap();
        fs::write(root.join("main.geox"), "from pings\n").unwrap();
        fs::write(root.join("out/result.json"), PRIOR).unwrap();
        let project = Self { directory, root };
        project.limits(1000, 10, 20_000);
        project
    }

    fn limits(&self, bytes: u64, rows: u64, timeout_ms: u64) {
        let text = format!(
            "[project]\nname = \"test\"\nlanguage = \"0.1\"\n\
             [datasets.pings]\npath = \"data/pings.csv\"\nformat = \"csv\"\n\
             [datasets.pings.schema]\nlon = \"Float64?\"\nlat = \"Float64?\"\n\
             [datasets.other]\npath = \"data/other.csv\"\nformat = \"csv\"\n\
             [datasets.other.schema]\nlon = \"Float64?\"\n\
             [policy]\nread_roots = [\"data\"]\nwrite_roots = [\"out\", \"data\"]\n\
             network = true\nmax_input_bytes = {bytes}\nmax_output_rows = {rows}\n\
             timeout_ms = {timeout_ms}\n"
        );
        fs::write(self.root.join("geox.toml"), text).unwrap();
    }

    fn manifest(&self) -> Manifest {
        load(&self.root.join("geox.toml")).unwrap()
    }

    fn execute(&self, manifest: &Manifest, output: &str, body: &str) -> Result<Counts, Diagnostic> {
        self.execute_query(manifest, output, body, query())
    }

    fn execute_query(
        &self,
        manifest: &Manifest,
        output: &str,
        body: &str,
        query: Query,
    ) -> Result<Counts, Diagnostic> {
        let worker = worker(&self.directory, body);
        Run {
            project: &self.root,
            manifest,
            dataset: manifest.dataset("pings").unwrap(),
            source: "main.geox",
            output,
            worker: &worker,
        }
        .execute(query)
    }

    /// Runs `body` and expects `code`, the prior result and no leftover file.
    fn fails(&self, body: &str, code: &str) -> Diagnostic {
        let error = self
            .execute(&self.manifest(), "out/new.json", body)
            .unwrap_err();
        assert_eq!(error.code.as_str(), code, "{body}: {error}");
        self.assert_untouched();
        error
    }

    fn assert_untouched(&self) {
        assert_eq!(self.read("out/result.json"), PRIOR);
        assert_eq!(fs::read_dir(self.root.join("out")).unwrap().count(), 1);
    }

    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.root.join(file)).unwrap()
    }
}

fn column(name: &str, ty: ColumnType) -> Column {
    let name = name.into();
    Column { name, ty }
}

fn output_column(name: &str, json: bool) -> OutputColumn {
    let name = name.into();
    OutputColumn {
        name,
        json,
        storage: None,
        nullable: false,
    }
}

fn query() -> Query {
    Query {
        parameters: Vec::new(),
        join: None,
        input_columns: vec![
            column("lon", ColumnType::Float64),
            column("lat", ColumnType::Float64),
        ],
        sql: "SELECT 1".into(),
        processed_sql: "SELECT 2".into(),
        groups_sql: Some("SELECT 3".into()),
        // Not in alphabetical order.
        output: vec![output_column("events", false), output_column("cell", false)],
    }
}

// Include the received job in a synthetic result, since a sandboxed worker
// cannot write it to a file for the test to inspect.
fn echoed_job(project: &Project) -> Value {
    let reply = replies(&DONE.replace("[2,", "[\"__JOB__\","));
    project
        .execute(&project.manifest(), "out/job.json", &reply)
        .unwrap();
    let result: Value = serde_json::from_str(&project.read("out/job.json")).unwrap();
    result[0]["events"].clone()
}

// A run that succeeds.

#[test]
fn a_run_sends_the_job_and_publishes_the_records() {
    let project = Project::new("run-publishes");
    let reply =
        r#"{"Done":{"rows":[[2,"b"],[1,"a\"\n"]],"input_rows":9,"processed_rows":5,"groups":3}}"#;
    let counts = project
        .execute(&project.manifest(), "out/new.json", &replies(reply))
        .unwrap();
    assert_eq!(
        json!(counts),
        json!({"input": 9, "filtered": 4, "invalid": 0, "processed": 5, "groups": 3, "output": 2})
    );
    assert_eq!(
        project.read("out/new.json"),
        "[{\"events\":2,\"cell\":\"b\"},{\"events\":1,\"cell\":\"a\\\"\\n\"}]\n"
    );
    assert_eq!(fs::read_dir(project.root.join("out")).unwrap().count(), 2);

    let job = echoed_job(&project);
    let fd = job["input"]["inherited_fd"].as_i64().unwrap();
    let snapshot = job["input"]["snapshot_fd"].as_i64().unwrap();
    assert!(fd >= 3 && snapshot >= 3 && fd != snapshot);
    assert_eq!(
        job,
        json!({
            "version": geox::job::JOB_VERSION,
            "preview_limit": null,
            "input": {"path": format!("/proc/self/fd/{fd}"), "inherited_fd": fd, "snapshot_fd": snapshot, "format": "Csv"},
            "query": query(),
            "max_input_bytes": 1000,
            "max_rows": 10,
            "memory_limit_bytes": MEMORY_LIMIT_BYTES,
        })
    );
}

#[test]
fn values_reach_the_file_unchanged() {
    let project = Project::new("run-values");
    let mut query = query();
    query.groups_sql = None;
    query.output[1].json = true;
    // A parser with less care changes the last digit of this number.
    let row = r#"[31.245270191439438,{"type":"Point","coordinates":[-0.0,9007199254740993]}]"#;
    let reply =
        format!(r#"{{"Done":{{"rows":[{row}],"input_rows":1,"processed_rows":1,"groups":null}}}}"#);
    let counts = project
        .execute_query(&project.manifest(), "out/new.json", &replies(&reply), query)
        .unwrap();
    // Without an aggregation the groups are the output rows.
    assert_eq!((counts.groups, counts.output), (1, 1));
    let written = project.read("out/new.json");
    assert!(
        written.starts_with(r#"[{"events":31.245270191439438,"cell":{"#),
        "{written}"
    );
    assert!(written.contains("[-0.0,9007199254740993]"), "{written}");
}

#[test]
fn an_empty_result_is_an_empty_array() {
    let project = Project::new("run-empty");
    let reply = r#"{"Done":{"rows":[],"input_rows":3,"processed_rows":0,"groups":0}}"#;
    let manifest = project.manifest();
    let counts = project.execute(&manifest, "out/new.json", &replies(reply));
    assert_eq!(counts.unwrap().output, 0);
    assert_eq!(project.read("out/new.json"), "[]\n");
}

#[test]
fn an_existing_file_is_refused_and_a_new_file_is_private() {
    let project = Project::new("run-permissions");
    let result = project.root.join("out/result.json");
    fs::set_permissions(&result, fs::Permissions::from_mode(0o640)).unwrap();
    let manifest = project.manifest();
    let error = project
        .execute(&manifest, "out/result.json", MUST_NOT_START)
        .unwrap_err();
    assert_eq!(error.code.as_str(), "GX-RUN-006");
    project.assert_untouched();
    project
        .execute(&manifest, "out/new.json", &replies(DONE))
        .unwrap();
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&result), 0o640);
    // Compare only owner bits, including any restrictions from the umask.
    let ordinary = project.root.join("out/ordinary");
    fs::write(&ordinary, "").unwrap();
    assert_eq!(
        mode(&project.root.join("out/new.json")),
        mode(&ordinary) & 0o600
    );
}

// Failures of the worker.

#[test]
fn each_reported_failure_has_its_code() {
    let project = Project::new("run-failures");
    for (failure, code, exit) in [
        ("DuplicateHeader", "GX-SCHEMA-001", 5),
        ("Schema", "GX-SCHEMA-002", 5),
        ("Coordinate", "GX-DATA-001", 5),
        ("Projection", "GX-DATA-002", 5),
        ("Area", "GX-RUN-001", 5),
        ("H3Polar", "GX-DATA-003", 5),
        ("RowLimit", "GX-RUN-003", 6),
        ("Memory", "GX-RUN-004", 6),
        ("Engine", "GX-RUN-001", 5),
    ] {
        let reply = json!({"Failed": {"failure": failure, "message": "raw value 91.5"}});
        let error = project.fails(&replies(&reply.to_string()), code);
        assert_eq!(error.code.exit_code() as i32, exit);
        // A diagnostic must not hold raw input data.
        assert!(!json!(error).to_string().contains("91.5"), "{error}");
    }
}

#[test]
fn a_failed_capability_probe_is_unavailable_and_preserves_the_result() {
    let project = Project::new("run-capability");
    for capability in ["DuckDb", "H3", "Distance", "Area", "Csv", "Parquet"] {
        let reply = json!({"Failed": {
            "failure": {"Unavailable": capability}, "message": "private worker details"
        }});
        let error = project.fails(&replies(&reply.to_string()), "GX-RUN-002");
        assert_eq!(error.code.exit_code() as i32, 3);
        assert_eq!(error.actual, Some(json!({"unavailable": capability})));
        assert!(!json!(error).to_string().contains("private worker details"));
    }
}

#[test]
fn a_broken_worker_is_a_failed_run() {
    let project = Project::new("run-broken");
    for body in [
        "failed\n",
        "",
        "echo\n",
        "{\"Done\":",
        &format!("bad-exit\n{}", replies(DONE)),
    ] {
        project.fails(body, "GX-RUN-001");
    }
    let signal = with_waiting_worker(
        &project,
        "wait\n",
        |pid| {
            // SAFETY: pid belongs to this test's waiting child.
            assert_eq!(unsafe { libc::kill(pid as i32, libc::SIGKILL) }, 0);
        },
        "GX-RUN-001",
    );
    assert!(signal.message.contains('9'), "{signal}");
}

#[test]
fn a_missing_worker_or_library_is_unavailable() {
    let project = Project::new("run-unavailable");
    let error = project.fails("missing-library\n", "GX-RUN-002");
    assert!(error.message.contains("DuckDB"));
    assert_eq!(error.code.exit_code() as i32, 3);

    let manifest = project.manifest();
    let plain_file = project.root.join("main.geox");
    for worker in [&project.directory.join("absent"), &plain_file] {
        let run = Run {
            project: &project.root,
            manifest: &manifest,
            dataset: manifest.dataset("pings").unwrap(),
            source: "main.geox",
            output: "out/new.json",
            worker,
        };
        let error = run.execute(query()).unwrap_err();
        assert_eq!(error.code.as_str(), "GX-RUN-002");
    }
    project.assert_untouched();
}

#[test]
fn invalid_provenance_prevents_publication() {
    let project = Project::new("run-invalid-provenance");
    for (key, value, code) in [
        ("input_hash", json!("a raw value"), "GX-RUN-001"),
        ("worker", json!("a path/to/a/file"), "GX-RUN-001"),
        ("input_bytes", json!(1001), "GX-POLICY-002"),
    ] {
        let mut reply: Value = serde_json::from_str(&replies(DONE)).unwrap();
        reply["Done"]["provenance"][key] = value;
        project.fails(&reply.to_string(), code);
    }
    // An old reply with no metadata must fail too.
    project.fails(DONE, "GX-RUN-001");
}

#[test]
fn a_result_that_does_not_add_up_is_refused() {
    let project = Project::new("run-inconsistent");
    for (rows, input, processed, groups) in [
        // More at a stage than before it.
        ("[[1,2]]", 1, 2, "1"),
        ("[[1,2]]", 5, 1, "2"),
        ("[[1,2],[1,2]]", 5, 5, "1"),
        // The query asked for the number of groups.
        ("[[1,2]]", 1, 1, "null"),
        // The query has two columns.
        ("[[1]]", 1, 1, "1"),
        ("[[1,2,3]]", 1, 1, "1"),
    ] {
        let reply = format!(
            r#"{{"Done":{{"rows":{rows},"input_rows":{input},"processed_rows":{processed},"groups":{groups}}}}}"#
        );
        project.fails(&replies(&reply), "GX-RUN-001");
    }
}

#[test]
fn the_parent_checks_the_row_limit_itself() {
    let project = Project::new("run-row-limit");
    project.limits(1000, 1, 20_000);
    let reply = r#"{"Done":{"rows":[[1,1],[2,2]],"input_rows":2,"processed_rows":2,"groups":2}}"#;
    let error = project.fails(&replies(reply), "GX-RUN-003");
    assert_eq!(error.expected, Some(json!({"max_output_rows": 1})));
}

fn with_waiting_worker(
    project: &Project,
    body: &str,
    action: impl FnOnce(u32) + Send,
    code: &str,
) -> Diagnostic {
    let watch = watch(&project.root.join("data/pings.csv"));
    // SAFETY: gettid has no arguments.
    let thread = unsafe { libc::gettid() } as u32;
    std::thread::scope(|scope| {
        let observe = scope.spawn(move || {
            wait_for_read(&watch);
            let pid = child_of(std::process::id(), thread);
            action(pid);
            pid
        });
        let error = project.fails(body, code);
        let pid = observe.join().unwrap();
        assert!(!Path::new("/proc").join(pid.to_string()).exists());
        error
    })
}

#[test]
fn a_worker_is_ended_at_the_timeout() {
    let project = Project::new("run-timeout");
    project.limits(1000, 10, 500);
    for body in ["wait\n", "closed\n", &format!("sent\n{}", replies(DONE))] {
        let started = Instant::now();
        let error = with_waiting_worker(&project, body, |_| {}, "GX-RUN-004");
        assert!(started.elapsed() < Duration::from_secs(5), "{body}");
        assert_eq!(error.expected, Some(json!({"timeout_ms": 500})));
    }
}

#[test]
fn pipe_thread_creation_failure_returns_a_diagnostic_without_results() {
    use std::os::unix::process::CommandExt;
    use std::process::Stdio;

    let project = Project::new("run-pipe-thread");
    // Keep the writer occupied if it starts. This worker stops reading
    // after 256 bytes and the job exceeds the pipe capacity.
    let worker = worker(&project.directory, "blocked\n");
    fs::write(
        project.root.join("main.geox"),
        format!("from pings |> derive note = \"{}\"", "x".repeat(1_000_000)),
    )
    .unwrap();
    for (args, stack_mib, role) in [
        (
            ["run", "main.geox", "--output", "out/new.json"],
            256,
            "job writer",
        ),
        (["preview", "main.geox", "--limit", "1"], 80, "reply reader"),
    ] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_geox"));
        command
            .args(args)
            .arg("--json")
            .env("GEOX_WORKER", &worker)
            .current_dir(&project.root)
            // The worker inherits the CLI's private process group.
            .process_group(0)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // In this CLI only, allow zero or one new thread stacks.
            .env("RUST_MIN_STACK", (stack_mib << 20).to_string());
        // SAFETY: setrlimit only reads the initialized limit in this child.
        unsafe {
            command.pre_exec(|| {
                let limit = libc::rlimit {
                    rlim_cur: 128 << 20,
                    rlim_max: 128 << 20,
                };
                if libc::setrlimit(libc::RLIMIT_AS, &limit) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let started = Instant::now();
        let cli = command.spawn().unwrap();
        let group = cli.id() as libc::pid_t;
        let output = cli.wait_with_output().unwrap();
        // The worker sleeps for 15 seconds if left to exit on its own.
        assert!(started.elapsed() < Duration::from_secs(5), "{role}");
        // SAFETY: signal zero checks group existence without sending a signal.
        assert_eq!(unsafe { libc::killpg(group, 0) }, -1, "{role}");
        assert_eq!(
            std::io::Error::last_os_error().raw_os_error(),
            Some(libc::ESRCH)
        );
        assert_eq!(output.status.code(), Some(5), "{output:?}");
        assert!(output.stderr.is_empty());
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["diagnostics"][0]["code"], "GX-RUN-001");
        assert!(
            report["diagnostics"][0]["message"]
                .as_str()
                .unwrap()
                .contains(role),
            "{report}"
        );
        for key in ["counts", "preview", "run"] {
            assert!(report.get(key).is_none());
        }
        project.assert_untouched();
    }
}

#[test]
fn an_endless_reply_is_cut_off() {
    let project = Project::new("run-endless");
    let error = project.fails("endless\n", "GX-RUN-004");
    assert_eq!(
        error.expected,
        Some(json!({"max_reply_bytes": MAX_REPLY_BYTES}))
    );
}

#[test]
fn full_pipes_do_not_block_the_run() {
    let project = Project::new("run-pipes");
    // Each amount is far more than a pipe holds.
    let body = format!("flood\n{}", replies(DONE));
    let mut long = query();
    long.sql = "x".repeat(1_000_000);
    let manifest = project.manifest();
    let counts = project.execute_query(&manifest, "out/flood", &body, long);
    assert_eq!(counts.unwrap().output, 1);

    // This worker never reads its job.
    let mut long = query();
    long.sql = "x".repeat(1_000_000);
    let body = format!("no-read\n{}", replies(DONE));
    let counts = project.execute_query(&manifest, "out/no-read", &body, long);
    assert_eq!(counts.unwrap().output, 1);
}

// The policy.

/// The worker of a run that the policy stops must never start.
const MUST_NOT_START: &str = "never-launch";

fn problem(error: &Diagnostic) -> &str {
    error.actual.as_ref().unwrap()["problem"].as_str().unwrap()
}

#[test]
fn the_output_must_lead_into_a_write_root() {
    let project = Project::new("run-write-roots");
    let outside = project.directory.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("kept.json"), PRIOR).unwrap();
    let out = project.root.join("out");
    symlink(&outside, out.join("parent")).unwrap();
    symlink(outside.join("kept.json"), out.join("link.json")).unwrap();
    symlink(outside.join("absent.json"), out.join("dangling.json")).unwrap();
    symlink("loop.json", out.join("loop.json")).unwrap();
    let absolute = outside.join("new.json");
    let manifest = project.manifest();
    for (output, expected) in [
        ("result.json", "outside_write_roots"),
        ("", "outside_write_roots"),
        ("output/result.json", "outside_write_roots"),
        ("out/../result.json", "outside_write_roots"),
        ("out/../../outside/new.json", "outside_write_roots"),
        (absolute.to_str().unwrap(), "outside_write_roots"),
        ("out/parent/new.json", "outside_write_roots"),
        ("out/link.json", "outside_write_roots"),
        ("out/dangling.json", "outside_write_roots"),
        ("out/loop.json", "unresolvable"),
    ] {
        let error = project
            .execute(&manifest, output, MUST_NOT_START)
            .unwrap_err();
        assert_eq!(error.code.as_str(), "GX-POLICY-001", "{output}");
        assert_eq!(error.code.exit_code() as i32, 4);
        assert_eq!(problem(&error), expected, "{output}");
    }
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);
}

#[test]
fn the_output_never_replaces_a_project_file() {
    let project = Project::new("run-project-files");
    // Every directory of the project is a write root here.
    let manifest = project.root.join("geox.toml");
    let text = project.read("geox.toml");
    let text = text.replace("[\"out\", \"data\"]", "[\".\"]");
    fs::write(&manifest, text).unwrap();
    let out = project.root.join("out");
    symlink("../main.geox", out.join("link.json")).unwrap();
    fs::hard_link(project.root.join("data/pings.csv"), out.join("hard.json")).unwrap();
    let manifest = project.manifest();
    for output in [
        "main.geox",
        "geox.toml",
        "data/pings.csv",
        "out/../data/pings.csv",
        // This dataset does not exist and the program does not read it.
        "data/other.csv",
        "out/link.json",
        "out/hard.json",
    ] {
        let error = project
            .execute(&manifest, output, MUST_NOT_START)
            .unwrap_err();
        assert_eq!(error.code.as_str(), "GX-POLICY-001", "{output}");
        assert_eq!(problem(&error), "project_file", "{output}");
    }
}

#[test]
fn a_link_inside_the_write_roots_stays_a_link() {
    let project = Project::new("run-inner-link");
    let out = project.root.join("out");
    symlink("result.json", out.join("latest.json")).unwrap();
    let manifest = project.manifest();
    symlink("missing.json", out.join("dangling.json")).unwrap();
    for link in ["out/latest.json", "out/dangling.json"] {
        let error = project
            .execute(&manifest, link, MUST_NOT_START)
            .unwrap_err();
        assert_eq!(error.code.as_str(), "GX-RUN-006");
        assert!(project.root.join(link).is_symlink());
    }
    assert_eq!(project.read("out/result.json"), PRIOR);
    assert!(!out.join("missing.json").exists());
}

#[test]
fn an_impossible_output_fails_before_the_worker_starts() {
    let project = Project::new("run-impossible-output");
    fs::create_dir(project.root.join("out/folder")).unwrap();
    let manifest = project.manifest();
    for output in ["out", "out/folder", "out/absent/result.json"] {
        let error = project
            .execute(&manifest, output, MUST_NOT_START)
            .unwrap_err();
        assert_eq!(error.code.as_str(), "GX-RUN-006", "{output}");
    }
}

#[test]
fn an_output_directory_that_changes_during_the_run_is_noticed() {
    let project = Project::new("run-swapped");
    let outside = project.directory.join("outside");
    fs::create_dir(&outside).unwrap();
    let body = format!("pause\n{}", replies(DONE));
    let manifest = project.manifest();
    let error = during(
        &project.root.join("data/pings.csv"),
        &project.directory,
        || {
            fs::rename(project.root.join("out"), project.directory.join("moved")).unwrap();
            symlink(&outside, project.root.join("out")).unwrap();
        },
        || project.execute(&manifest, "out/new.json", &body),
    );
    assert_eq!(error.unwrap_err().code.as_str(), "GX-POLICY-001");
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);
    let moved = fs::read_to_string(project.directory.join("moved/result.json"));
    assert_eq!(moved.unwrap(), PRIOR);
}

/// The superuser may write anywhere, so the test shows nothing there.
#[test]
fn a_read_only_output_is_kept() {
    let project = Project::new("run-read-only");
    let done = replies(DONE);
    for read_only in ["out/result.json", "out"] {
        let path = project.root.join(read_only);
        let before = fs::metadata(&path).unwrap().permissions();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o555)).unwrap();
        let mut write = fs::OpenOptions::new();
        let is_superuser = read_only != "out" && write.write(true).open(&path).is_ok();
        if !is_superuser {
            let output = if read_only == "out" {
                "out/new.json"
            } else {
                read_only
            };
            let error = project
                .execute(&project.manifest(), output, &done)
                .unwrap_err();
            assert_eq!(error.code.as_str(), "GX-RUN-006");
            project.assert_untouched();
        }
        fs::set_permissions(&path, before).unwrap();
        if is_superuser {
            return;
        }
    }
}

#[test]
fn the_dataset_must_lead_into_a_read_root() {
    let project = Project::new("run-read-roots");
    let secret = project.root.join("secret.csv");
    fs::write(&secret, "lon,lat\n").unwrap();
    // The manifest was loaded before the file became a link.
    let manifest = project.manifest();
    let dataset = project.root.join("data/pings.csv");
    for target in [secret.as_path(), Path::new("/etc/passwd")] {
        fs::remove_file(&dataset).unwrap();
        symlink(target, &dataset).unwrap();
        let run = project.execute(&manifest, "out/new.json", MUST_NOT_START);
        let error = run.unwrap_err();
        assert_eq!(error.code.as_str(), "GX-POLICY-001");
        assert_eq!(problem(&error), "outside_read_roots");
    }
    project.assert_untouched();
}

#[test]
fn the_dataset_must_be_a_file_of_the_allowed_size() {
    let project = Project::new("run-input");
    let dataset = project.root.join("data/pings.csv");
    let size = fs::metadata(&dataset).unwrap().len();
    project.limits(size - 1, 10, 20_000);
    let error = project.fails(MUST_NOT_START, "GX-POLICY-002");
    assert_eq!(error.expected, Some(json!({"max_input_bytes": size - 1})));
    assert_eq!(error.code.exit_code() as i32, 6);
    // A file of exactly the limit is read.
    project.limits(size, 10, 20_000);
    let reply = json!({"Failed":{"failure":"Schema", "message":""}});
    project.fails(&reply.to_string(), "GX-SCHEMA-002");
    fs::remove_file(&dataset).unwrap();
    project.fails(MUST_NOT_START, "GX-RUN-001");
    // Opening a pipe that nobody writes to would block forever.
    let made = Command::new("mkfifo").arg(&dataset).status();
    assert!(made.unwrap().success());
    project.fails(MUST_NOT_START, "GX-RUN-001");
}

#[test]
fn an_oversized_file_at_worker_open_has_the_same_policy_diagnostic() {
    let project = Project::new("run-input-worker");
    let reply = json!({"Failed": {
        "failure": {"InputSize": {"bytes": 1001}},
        "message": "private worker details"
    }});
    let error = project.fails(&replies(&reply.to_string()), "GX-POLICY-002");
    assert_eq!(error.code.exit_code() as i32, 6);
    assert_eq!(error.expected, Some(json!({"max_input_bytes": 1000})));
    assert_eq!(
        error.actual,
        Some(json!({"dataset": "pings", "bytes": 1001}))
    );
    assert!(!error.message.contains("private"));
}

// The worker path, the refusal and the command line.

#[test]
fn the_worker_comes_from_the_variable_or_the_program_directory() {
    let executable = Path::new("/opt/geox/geox");
    let found = find_worker(None, executable).unwrap();
    assert_eq!(found, Path::new("/opt/geox/geox-worker"));
    let found = find_worker(Some(OsStr::new("/x/worker")), executable).unwrap();
    assert_eq!(found, Path::new("/x/worker"));
    // These would be looked up in PATH or in the current directory.
    for relative in ["", "geox-worker", "./geox-worker"] {
        let error = find_worker(Some(OsStr::new(relative)), executable).unwrap_err();
        assert_eq!(error.code.as_str(), "GX-RUN-002", "{relative}");
    }
}

#[test]
fn a_refusal_names_the_unspecified_points() {
    let refusal = Refusal {
        span: Span::new(3, 9),
        unspecified: vec![Unspecified::NullOperand, Unspecified::SortTies],
    };
    let error = refused("main.geox", &refusal);
    assert_eq!(error.code.as_str(), "GX-RUN-005");
    assert_eq!(error.code.exit_code() as i32, 3);
    assert_eq!(
        json!(error)["span"],
        json!({"file": "main.geox", "start": 3, "end": 9})
    );
    let names = json!({"unspecified": ["null_operand", "sort_ties"]});
    assert_eq!(error.actual, Some(names));
}

#[test]
fn run_needs_one_file_and_one_output() {
    for args in [
        &["run"][..],
        &["run", "a.geox"],
        &["run", "--output", "o.json"],
        &["run", "a.geox", "--output"],
        &["run", "a.geox", "--output", "-o.json"],
        &["run", "--output", "--", "a.geox"],
        &["run", "a.geox", "b.geox", "--output", "o.json"],
        &["run", "a.geox", "--output", "o.json", "--output", "p.json"],
        &["run", "a.geox", "--output", "o.json", "--force"],
        // After `--` it is a file name.
        &["run", "a.geox", "--", "--output", "o.json"],
    ] {
        assert_failure(&[&["--json"], args].concat(), 2, "GX-CLI-001");
    }
}

/// Runs the built program in `directory`.
fn geox_run(directory: &Path, worker: &OsStr, args: &[&str]) -> (Option<i32>, Value) {
    let output = Command::new(env!("CARGO_BIN_EXE_geox"))
        .args(["run", "--json"])
        .args(args)
        .env("GEOX_WORKER", worker)
        .current_dir(directory)
        .output()
        .unwrap();
    let report = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&output.stderr)));
    (output.status.code(), report)
}

/// The first-run project with its data and a prior result.
fn first_run(name: &str) -> PathBuf {
    let directory = project_without_data(name);
    let data = include_str!("../../fixtures/first-run/pings.csv");
    fs::write(directory.join("pings.csv"), data).unwrap();
    fs::create_dir(directory.join("out")).unwrap();
    fs::write(directory.join("out/result.json"), PRIOR).unwrap();
    directory
}

const FIRST_RUN: [&str; 3] = ["main.geox", "--output", "out/new.json"];

#[test]
fn run_reports_static_errors_first() {
    let directory = first_run("run-static");
    for (file, code) in [
        ("invalid-syntax.geox", "GX-PARSE-001"),
        ("unknown-field.geox", "GX-BIND-001"),
        ("missing.geox", "GX-CLI-003"),
    ] {
        let args = ["--output", "out/result.json", file];
        let (status, report) = geox_run(&directory, OsStr::new("/absent"), &args);
        assert_eq!(status, Some(2));
        assert_eq!(report["diagnostics"][0]["code"], code);
    }
    let result = fs::read_to_string(directory.join("out/result.json"));
    assert_eq!(result.unwrap(), PRIOR);
}

#[test]
fn run_writes_the_first_run_result() {
    let directory = first_run("run-first");
    let done = DONE.replace("[2,\"a\"]", "[\"822d57fffffffff\",2]");
    let worker = worker(&directory, &replies(&done));
    let (status, mut report) = geox_run(&directory, worker.as_os_str(), &FIRST_RUN);
    assert_eq!(status, Some(0), "{report}");
    let run = report.as_object_mut().unwrap().remove("run").unwrap();
    let schema: Value =
        serde_json::from_str(include_str!("../../spec/schemas/run-v4.json")).unwrap();
    crate::plan::validate(&schema, &schema, &run).unwrap();
    assert_eq!(run["counts"], report["counts"]);
    assert_eq!(run["input"]["hash_basis"], "sealed_snapshot_after_copy");
    assert_eq!(run["output"]["schema"][0]["type"], "H3Cell<2>");
    assert_eq!(run["versions"]["job"], geox::job::JOB_VERSION);
    assert_eq!(run["policy"]["memory_limit_bytes"], MEMORY_LIMIT_BYTES);
    assert_eq!(run["policy"]["max_reply_bytes"], MAX_REPLY_BYTES);
    assert!(!run.to_string().contains("pings.csv"));
    assert!(!run.to_string().contains("822d57fffffffff"));
    assert_eq!(
        report,
        json!({
            "schema_version": 1,
            "ok": true,
            "diagnostics": [],
            "counts": {
                "input": 3, "filtered": 1, "invalid": 0, "processed": 2, "groups": 1, "output": 1
            }
        })
    );
    let result = fs::read(directory.join("out/new.json")).unwrap();
    assert_eq!(run["output"]["hash"], geox::digest::bytes(&result));
    assert_eq!(run["output"]["bytes"], result.len());
    let expected = include_str!("../../fixtures/first-run/expected.json");
    assert_eq!(
        serde_json::from_slice::<Value>(&result).unwrap(),
        serde_json::from_str::<Value>(expected).unwrap()
    );

    let output = Command::new(env!("CARGO_BIN_EXE_geox"))
        .arg("run")
        .args(["main.geox", "--output", "out/text.json"])
        .env("GEOX_WORKER", &worker)
        .current_dir(&directory)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert!(output.stderr.is_empty());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("out/text.json") && text.contains("filtered: 1"));
}

#[test]
fn the_manifest_uses_checked_source_bytes_and_the_effective_policy() {
    let directory = first_run("run-source-hash");
    let source = directory.join("main.geox");
    let original = fs::read(&source).unwrap();
    let manifest = directory.join("geox.toml");
    let request = fs::read_to_string(&manifest)
        .unwrap()
        .replace("network = false", "network = true");
    fs::write(manifest, request).unwrap();

    // An external editor changes the source after the compiler checked it.
    let done = DONE.replace("[2,\"a\"]", "[\"822d57fffffffff\",2]");
    let worker = worker(&directory, &format!("pause\n{}", replies(&done)));
    let invoke = |output| {
        let (status, report) = geox_run(
            &directory,
            worker.as_os_str(),
            &["main.geox", "--output", output],
        );
        assert_eq!(status, Some(0), "{report}");
        report["run"].clone()
    };
    let first = during(
        &directory.join("pings.csv"),
        &directory,
        || {
            fs::write(&source, [&original[..], b"# private comment\n"].concat()).unwrap();
        },
        || invoke("out/first.json"),
    );
    let edited = fs::read(&source).unwrap();
    let second = invoke("out/second.json");
    assert_ne!(original, edited);
    assert_eq!(first["source_hash"], geox::digest::bytes(&original));
    assert_eq!(second["source_hash"], geox::digest::bytes(&edited));
    assert_eq!(first["plan"], second["plan"]);
    assert_eq!(first["policy"]["network"], false);
    assert!(!second.to_string().contains("private comment"));
}

#[test]
fn a_failed_run_exits_with_the_code_of_its_diagnostic() {
    let directory = first_run("run-failed");
    let reply = r#"{"Failed":{"failure":"Coordinate","message":""}}"#;
    let failing = worker(&directory, &replies(reply));
    for (worker, exit, code) in [
        (failing.as_os_str(), 5, "GX-DATA-001"),
        (OsStr::new("/absent/geox-worker"), 3, "GX-RUN-002"),
        (OsStr::new("fake-worker"), 3, "GX-RUN-002"),
    ] {
        let (status, report) = geox_run(&directory, worker, &FIRST_RUN);
        assert_eq!(status, Some(exit), "{report}");
        assert!(report.get("run").is_none() && report.get("counts").is_none());
        assert_eq!(report["diagnostics"][0]["code"], code);
        let result = fs::read_to_string(directory.join("out/result.json"));
        assert_eq!(result.unwrap(), PRIOR);
    }
}

#[test]
fn an_unspecified_program_is_not_run() {
    let directory = first_run("run-unspecified");
    let worker = worker(&directory, MUST_NOT_START);
    for (stages, expected) in [
        (
            "sort lon",
            json!(["nan_comparison", "null_placement", "sort_ties"]),
        ),
        (
            "filter is_present(lon) and lon >= 0",
            json!(["null_operand"]),
        ),
        (
            "filter is_present(lon) |> filter lon / 2 >= 0",
            json!(["float_non_finite"]),
        ),
        (
            "filter is_present(lon) |> summarize n = count() by lon",
            json!(["nan_comparison"]),
        ),
    ] {
        let source = format!("from pings\n|> {stages}\n");
        fs::write(directory.join("main.geox"), &source).unwrap();
        let (status, report) = geox_run(&directory, worker.as_os_str(), &FIRST_RUN);
        assert_eq!(status, Some(3), "{report}");
        let error = &report["diagnostics"][0];
        assert_eq!(error["code"], "GX-RUN-005");
        let start = source.rfind("|>").unwrap() as u64;
        assert!(error["span"]["start"].as_u64().unwrap() >= start);
        assert_eq!(error["actual"]["unspecified"], expected, "{stages}");
    }
}

#[test]
fn preview_requires_one_positive_limit_and_never_accepts_a_destination() {
    for args in [
        &["main.geox"][..],
        &["main.geox", "--limit"],
        &["main.geox", "--limit", "0"],
        &["main.geox", "--limit", "-1"],
        &["main.geox", "--limit", "+1"],
        &["main.geox", "--limit", "1.5"],
        &["main.geox", "--limit", "18446744073709551616"],
        &["main.geox", "--limit", "1", "--limit", "2"],
        &["main.geox", "--limit", "1", "--output", "out/result.json"],
        &["main.geox", "--", "--limit", "1"],
        &["--limit", "1"],
        &["main.geox", "other.geox", "--limit", "1"],
    ] {
        assert_failure(&[&["preview", "--json"], args].concat(), 2, "GX-CLI-001");
    }
}

#[test]
fn an_incomplete_order_is_refused_even_for_a_one_row_preview() {
    let directory = first_run("preview-ties");
    let worker = worker(&directory, MUST_NOT_START);
    fs::write(
        directory.join("main.geox"),
        "from pings |> derive label = \"a\" |> derive b = true |> select label, b |> sort label",
    )
    .unwrap();
    let (status, report) = preview(&directory, &worker, "1");
    assert_eq!(status, 3, "{report}");
    assert_eq!(report["diagnostics"][0]["code"], "GX-RUN-005");
    assert_eq!(
        report["diagnostics"][0]["actual"]["unspecified"],
        json!(["sort_ties"])
    );
    assert!(report.get("preview").is_none());
}

fn preview(directory: &Path, worker: &Path, limit: &str) -> (i32, Value) {
    let output = Command::new(env!("CARGO_BIN_EXE_geox"))
        .args(["preview", "--limit", limit, "--json", "--", "main.geox"])
        .env("GEOX_WORKER", worker)
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(output.stderr.is_empty());
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(report.get("run").is_none());
    (output.status.code().unwrap(), report)
}

#[test]
fn preview_returns_a_labeled_prefix_and_full_counts_without_publishing() {
    let directory = first_run("preview-partial");
    let done = r#"{"Done":{"rows":[["822d57fffffffff",1]],"output_rows":2,"input_rows":4,"processed_rows":3,"groups":2}}"#;
    let worker = worker(&directory, &replies(done));
    let (status, report) = preview(&directory, &worker, "1");
    assert_eq!(status, 0, "{report}");
    let result = &report["preview"];
    let schema: Value =
        serde_json::from_str(include_str!("../../spec/schemas/preview-v2.json")).unwrap();
    crate::plan::validate(&schema, &schema, result).unwrap();
    assert_eq!(
        result["rows"],
        json!([{"cell":"822d57fffffffff","events":1}])
    );
    assert_eq!(result["partial"], true);
    assert_eq!(result["ordered"], true);
    assert_eq!(result["returned"], 1);
    assert_eq!(
        result["counts"],
        json!({"input":4,"processed":3,"groups":2,"output":2,"invalid":0,"filtered":1})
    );
    assert_eq!(result["policy"]["max_input_bytes"], 10485760);
    assert_eq!(result["policy"]["timeout_ms"], 10000);
    let embedded = replies(&done.replace("\"822d57fffffffff\"", "\"__JOB__\""));
    let observer = self::worker(&directory, &embedded);
    let (status, report) = preview(&directory, &observer, "1");
    assert_eq!(status, 0, "{report}");
    let job = &report["preview"]["rows"][0]["cell"];
    assert_eq!(job["max_rows"], 10000);
    assert_eq!(job["preview_limit"], 1);
    let worker = self::worker(&directory, &replies(done));
    let output = Command::new(env!("CARGO_BIN_EXE_geox"))
        .args(["preview", "main.geox", "--limit", "1"])
        .env("GEOX_WORKER", &worker)
        .current_dir(&directory)
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("Partial preview") && text.contains("1 of 2"));
    assert!(text.contains("822d57fffffffff"));
    assert_eq!(
        fs::read_to_string(directory.join("out/result.json")).unwrap(),
        PRIOR
    );
    assert_eq!(fs::read_dir(directory.join("out")).unwrap().count(), 1);
}

#[test]
fn preview_can_be_empty_or_exact_and_does_not_require_an_output_directory() {
    let project = Project::new("preview-complete");
    fs::rename(project.root.join("out"), project.directory.join("prior")).unwrap();
    project.limits(u64::from(u32::MAX), 2000, 60000);
    for (limit, rows, count, effective) in
        [("1", json!([[40, 45]]), 1, 1), ("3000", json!([]), 0, 1000)]
    {
        let done =
            json!({"Done":{"rows":rows,"input_rows":count,"processed_rows":count,"groups":null}});
        let worker = worker(&project.directory, &replies(&done.to_string()));
        let (status, report) = preview(&project.root, &worker, limit);
        assert_eq!(status, 0, "{report}");
        let result = &report["preview"];
        assert_eq!(result["partial"], false);
        assert_eq!(result["ordered"], false);
        assert_eq!(result["returned"], count);
        assert_eq!(result["requested_limit"], limit.parse::<u64>().unwrap());
        assert_eq!(result["effective_limit"], effective);
        assert_eq!(result["policy"]["max_input_bytes"], 64 << 20);
        assert_eq!(result["policy"]["timeout_ms"], 30000);
        assert_eq!(result["policy"]["write"], false);
        assert_eq!(result["policy"]["network"], false);
        assert!(!project.root.join("out").exists());
    }
}

#[test]
fn preview_rejects_inconsistent_or_over_budget_replies_and_redacts_failures() {
    let project = Project::new("preview-bad-reply");
    project.limits(1000, 2, 20000);
    for (reply, exit, code) in [
        (
            json!({"Done":{"rows":[],"input_rows":2,"processed_rows":2,"groups":null,"output_rows":2}}),
            5,
            "GX-RUN-001",
        ),
        (
            json!({"Done":{"rows":[[1,2],[3,4]],"input_rows":2,"processed_rows":2,"groups":null}}),
            5,
            "GX-RUN-001",
        ),
        (
            json!({"Done":{"rows":[[1,2]],"input_rows":3,"processed_rows":3,"groups":null,"output_rows":3}}),
            6,
            "GX-RUN-003",
        ),
        (
            json!({"Failed":{"failure":"Coordinate","message":"private data"}}),
            5,
            "GX-DATA-001",
        ),
    ] {
        let worker = worker(&project.directory, &replies(&reply.to_string()));
        let (status, report) = preview(&project.root, &worker, "1");
        assert_eq!(status, exit, "{report}");
        assert_eq!(report["diagnostics"][0]["code"], code);
        assert!(report.get("preview").is_none());
        assert!(!report.to_string().contains("private data"));
    }
    let worker = worker(&project.directory, "endless\n");
    let (status, report) = preview(&project.root, &worker, "1");
    assert_eq!(status, 6);
    assert_eq!(
        report["diagnostics"][0]["expected"]["max_reply_bytes"],
        4 << 20
    );
    project.assert_untouched();
}

#[test]
fn preview_checks_input_size_before_starting_the_worker() {
    let project = Project::new("preview-size");
    project.limits(1, 2, 20000);
    let worker = worker(&project.directory, MUST_NOT_START);
    let (status, report) = preview(&project.root, &worker, "1");
    assert_eq!(status, 6);
    assert_eq!(report["diagnostics"][0]["code"], "GX-POLICY-002");
    project.assert_untouched();
}

#[test]
fn spatial_join_counts_require_a_consistent_pair_expansion() {
    use geox::job::JoinQuery;
    use geox::spatial::{Predicate, Zone};
    let project = Project::new("join-inconsistent");
    let manifest = project.manifest();
    let mut reply: Value = serde_json::from_str(&replies(DONE)).unwrap();
    let zone = Zone::parse("A", "[[[0,0],[1,0],[1,1],[0,0]]]").unwrap();
    for counts in [
        Value::Null,
        json!({"left": 1, "matched": 1, "unmatched": 0, "multi_match": 0, "pairs": 1}),
        json!({"left": 2, "matched": 1, "unmatched": 2, "multi_match": 0, "pairs": 1}),
        json!({"left": 2, "matched": 1, "unmatched": 1, "multi_match": 1, "pairs": 1}),
        json!({"left": 2, "matched": 1, "unmatched": 1, "multi_match": 1, "pairs": 3}),
        json!({"left": 2, "matched": 0, "unmatched": 2, "multi_match": 0, "pairs": 0}),
        json!({"left": 2, "matched": u64::MAX, "unmatched": 3, "multi_match": 0, "pairs": 1}),
    ] {
        let mut query = query();
        query.join = Some(JoinQuery {
            dataset: None,
            predicate: Predicate::Within,
            zones: vec![zone.clone(); 2],
            can_reduce_pairs: true,
            counts_sql: String::new(),
        });
        reply["Done"]["join"] = counts;
        let error = project
            .execute_query(&manifest, "out/new.json", &reply.to_string(), query)
            .unwrap_err();
        assert_eq!(error.code.as_str(), "GX-RUN-001");
        project.assert_untouched();
    }
    project.fails(
        r#"{"Failed":{"failure":{"Unavailable":"Geos"},"message":"missing"}}"#,
        "GX-RUN-002",
    );
}

#[test]
fn spatial_join_pins_both_files_and_shares_cancellation_and_deadline() {
    use geox::job::JoinQuery;
    use geox::spatial::Predicate;
    use std::sync::atomic::{AtomicBool, Ordering};
    let project = Project::new("join-lifecycle");
    let path = project.root.join("geox.toml");
    let text = fs::read_to_string(&path).unwrap().replace(
        "[datasets.other.schema]\nlon = \"Float64?\"",
        "[datasets.other.schema]\nlabel = \"String\"\ncoordinates = \"String\"",
    );
    fs::write(path, text).unwrap();
    let points = project.root.join("data/pings.csv");
    let areas = project.root.join("data/other.csv");
    fs::write(&areas, "zones").unwrap();
    let manifest = project.manifest();
    let mut second: Value = serde_json::from_str(&replies(DONE)).unwrap();
    second["Done"]["join"] = json!({"left":2,"matched":1,"unmatched":1,"multi_match":0,"pairs":1});
    let first = json!({"Zones":{"provenance":second["Done"]["provenance"],
        "zones":[{"label":"district","coordinates":[[[[0,0],[1,0],[0,1],[0,0]]]]}]}});
    let run = |mode: &str, flag: &AtomicBool, manifest: &Manifest| {
        let worker = worker(
            &project.directory,
            &format!("join-{mode}\n{first}\n{second}"),
        );
        let mut query = query();
        query.join = Some(JoinQuery {
            predicate: Predicate::Within,
            zones: vec![],
            dataset: Some("other".into()),
            can_reduce_pairs: true,
            counts_sql: String::new(),
        });
        Run {
            project: &project.root,
            manifest,
            dataset: manifest.dataset("pings").unwrap(),
            source: "main.geox",
            output: "out/new.json",
            worker: &worker,
        }
        .execute_cancellable(query, flag)
    };
    for (mode, file) in [("right", &areas), ("left", &points)] {
        let watched = watch(file);
        let cancel = AtomicBool::new(false);
        std::thread::scope(|scope| {
            let job = scope.spawn(|| run(mode, &cancel, &manifest));
            wait_for_read(&watched);
            cancel.store(true, Ordering::Relaxed);
            let err = job.join().unwrap().unwrap_err();
            assert_eq!(err.code.as_str(), "GX-RUN-007");
        });
        project.assert_untouched();
    }
    let cancel = AtomicBool::new(false);
    let manifest_path = project.root.join("geox.toml");
    let timed = fs::read_to_string(&manifest_path)
        .unwrap()
        .replace("timeout_ms = 20000", "timeout_ms = 500");
    fs::write(manifest_path, timed).unwrap();
    let error = run("delay", &cancel, &project.manifest()).unwrap_err();
    assert_eq!(error.code.as_str(), "GX-RUN-004");
    project.assert_untouched();
    during(
        &areas,
        &project.directory,
        || {
            for path in [&areas, &points] {
                fs::rename(path, path.with_extension("held")).unwrap();
                fs::write(path, "changed").unwrap();
            }
        },
        || run("pin", &cancel, &manifest),
    )
    .unwrap();
}

#[test]
fn invalid_geoparquet_reply_leaves_no_file() {
    let project = Project::new("invalid-geo-reply");
    let mut q = query();
    q.output[0].storage = Some(ColumnType::Int64);
    q.output[1].json = true;
    q.output[1].storage = Some(ColumnType::Point);
    let response = replies(&DONE.replace("\"a\"", r#"{"lon":200,"lat":45}"#));
    let error = project
        .execute_query(&project.manifest(), "out/new.parquet", &response, q)
        .unwrap_err();
    assert_eq!(error.code.as_str(), "GX-RUN-006");
    project.assert_untouched();
}

#[test]
fn repeated_property_names_can_exceed_the_file_limit_before_publication() {
    let project = Project::new("json-file-limit");
    let count = 1024;
    project.limits(1000, count, 20_000);
    let rows = vec![json!([2, {"lon":40, "lat":45}]); count as usize];
    let response = replies(
        &json!({"Done":{"rows":rows,"input_rows":count,"processed_rows":count,"groups":count}})
            .to_string(),
    );
    assert!(response.len() < 64 * 1024);
    for output in ["out/new.json", "out/new.geojson"] {
        let mut q = query();
        q.output[0].name = "a".repeat((MAX_REPLY_BYTES / count) as usize);
        q.output[1].json = true;
        q.output[1].storage = Some(ColumnType::Point);
        let error = project
            .execute_query(&project.manifest(), output, &response, q)
            .unwrap_err();
        assert_eq!(error.code.as_str(), "GX-RUN-006");
        assert!(error.message.contains("64 MiB"));
        project.assert_untouched();
    }
}
