use std::fs;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use geox::run::Run;
use serde_json::Value;

use super::{
    child_of, first_run, query, replies, wait_for_read, watch, worker, Project, DONE, PRIOR,
};

#[test]
fn the_cli_reaps_a_canceled_worker_and_reports_no_result() {
    let done = replies(&DONE.replace("[2,\"a\"]", "[\"822d57fffffffff\",2]"));
    for (command, options, mode, signal) in [
        ("run", ["--output", "out/new.json"], "wait", libc::SIGINT),
        ("preview", ["--limit", "1"], "closed", libc::SIGTERM),
        // Even a complete reply is provisional while the worker still runs.
        ("run", ["--output", "out/new.json"], "sent", libc::SIGTERM),
    ] {
        let directory = first_run("cancel-cli");
        let worker = worker(&directory, &format!("{mode}\n{done}"));
        let watch = watch(&directory.join("pings.csv"));
        let started = Instant::now();
        let cli = Command::new(env!("CARGO_BIN_EXE_geox"))
            .args([command, "main.geox", "--json"])
            .args(options)
            .env("GEOX_WORKER", worker)
            .current_dir(&directory)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        wait_for_read(&watch);
        let pid = child_of(cli.id(), cli.id());
        // SAFETY: this is the spawned CLI, still waiting for its worker.
        assert_eq!(unsafe { libc::kill(cli.id() as i32, signal) }, 0);
        let output = cli.wait_with_output().unwrap();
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

        assert!(!std::path::Path::new("/proc").join(pid.to_string()).exists());
    }
}

#[test]
fn canceling_one_blocked_writer_leaves_another_run_alone() {
    let project = Project::new("cancel-pipe");
    let other = Project::new("cancel-other");
    let manifest = project.manifest();
    // Wait until the parent has begun writing. The worker will never drain
    // the rest of the job, which exceeds the pipe capacity.
    let worker = worker(&project.directory, "blocked\n");
    let watch = watch(&project.root.join("data/pings.csv"));
    let run = Run {
        project: &project.root,
        manifest: &manifest,
        dataset: manifest.dataset("pings").unwrap(),
        source: "main.geox",
        output: "out/new.json",
        worker: &worker,
    };

    let canceled = AtomicBool::new(true);
    let error = run.execute_cancellable(query(), &canceled).unwrap_err();
    assert_eq!(error.code.as_str(), "GX-RUN-007");

    let cancel = AtomicBool::new(false);
    let mut large = query();
    large.sql = "x".repeat(1_000_000);
    let started = Instant::now();
    thread::scope(|scope| {
        let blocked = scope.spawn(|| run.execute_cancellable(large, &cancel));
        wait_for_read(&watch);
        let independent =
            scope.spawn(|| other.execute(&other.manifest(), "out/new.json", &replies(DONE)));
        cancel.store(true, Ordering::Relaxed);
        let error = blocked.join().unwrap().unwrap_err();
        assert_eq!(error.code.as_str(), "GX-RUN-007");
        assert_eq!(independent.join().unwrap().unwrap().output, 1);
    });
    assert!(started.elapsed() < Duration::from_secs(4));
    project.assert_untouched();
}
