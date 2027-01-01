use std::fs;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use geox::run::Run;
use serde_json::Value;

use super::{first_run, query, replies, script, Project, DONE, PRIOR};

#[test]
fn the_cli_reaps_a_canceled_worker_and_reports_no_result() {
    let done = replies(&DONE.replace("[2,\"a\"]", "[\"822d57fffffffff\",2]"));
    for (command, options, before, signal) in [
        ("run", ["--output", "out/result.json"], "", "INT"),
        ("preview", ["--limit", "1"], "exec >&-", "TERM"),
        // Even a complete reply is provisional while the worker still runs.
        (
            "run",
            ["--output", "out/result.json"],
            &format!("{done}\nexec >&-"),
            "TERM",
        ),
    ] {
        let directory = first_run("cancel-cli");
        let body = format!("echo $$ > pid\n{before}\nkill -{signal} $PPID\nexec sleep 8");
        let worker = script(&directory, &body);
        let started = Instant::now();
        let output = Command::new(env!("CARGO_BIN_EXE_geox"))
            .args([command, "main.geox", "--json"])
            .args(options)
            .env("GEOX_WORKER", worker)
            .current_dir(&directory)
            .output()
            .unwrap();
        assert!(started.elapsed() < Duration::from_secs(4));
        assert_eq!(output.status.code(), Some(6));
        assert!(output.stderr.is_empty());
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["ok"], false);
        assert_eq!(report["diagnostics"][0]["code"], "GX-RUN-007");
        for field in ["run", "counts", "preview"] {
            assert!(report.get(field).is_none());
        }
        assert_eq!(
            fs::read_to_string(directory.join("out/result.json")).unwrap(),
            PRIOR
        );
        assert_eq!(fs::read_dir(directory.join("out")).unwrap().count(), 1);
        let pid = fs::read_to_string(directory.join("pid")).unwrap();
        assert!(!std::path::Path::new("/proc").join(pid.trim()).exists());
    }
}

#[test]
fn canceling_one_blocked_writer_leaves_another_run_alone() {
    let project = Project::new("cancel-pipe");
    let other = Project::new("cancel-other");
    let manifest = project.manifest();
    // Wait until the parent has begun writing. The worker will never drain
    // the rest of the job, which exceeds the pipe capacity.
    let worker = script(
        &project.directory,
        "head -c 1 >/dev/null\necho $$ > pid\nexec sleep 8",
    );
    let run = Run {
        project: &project.root,
        manifest: &manifest,
        dataset: manifest.dataset("pings").unwrap(),
        source: "main.geox",
        output: "out/result.json",
        worker: &worker,
    };
    let pid = project.directory.join("pid");
    let canceled = AtomicBool::new(true);
    let error = run.execute_cancellable(query(), &canceled).unwrap_err();
    assert_eq!(error.code.as_str(), "GX-RUN-007");
    assert!(!pid.exists());

    let cancel = AtomicBool::new(false);
    let mut large = query();
    large.sql = "x".repeat(1_000_000);
    let started = Instant::now();
    thread::scope(|scope| {
        let blocked = scope.spawn(|| run.execute_cancellable(large, &cancel));
        while !pid.exists() {
            assert!(started.elapsed() < Duration::from_secs(4));
            thread::sleep(Duration::from_millis(5));
        }
        let independent =
            scope.spawn(|| other.execute(&other.manifest(), "out/result.json", &replies(DONE)));
        cancel.store(true, Ordering::Relaxed);
        let error = blocked.join().unwrap().unwrap_err();
        assert_eq!(error.code.as_str(), "GX-RUN-007");
        assert_eq!(independent.join().unwrap().unwrap().output, 1);
    });
    assert!(started.elapsed() < Duration::from_secs(4));
    project.assert_untouched();
}
