use std::fs::{File, OpenOptions};
use std::process::Command;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use geox::job::{Failure, MAX_SNAPSHOT_BYTES};
use serde_json::json;

use super::{failure, first_run, run_fixture, Engine, Folder, MEMORY};

// The pinned DuckDB build checks its filesystem before opening the URL. A
// missing extension or a connection error would not demonstrate a denial.
fn assert_denied(message: &str) {
    assert_eq!(
        message.lines().next(),
        Some("Permission Error: File system LocalFileSystem has been disabled by configuration"),
        "{message}"
    );
}

#[test]
fn a_job_cannot_read_remote_files() {
    // Use loopback and port zero so no test needs DNS or a listening server.
    for (input, sql) in [
        (
            "pings.csv",
            "SELECT * FROM read_csv('https://127.0.0.1:0/data.csv')",
        ),
        (
            "pings.parquet",
            "SELECT * FROM read_parquet('http://127.0.0.1:0/data.parquet')",
        ),
    ] {
        let mut job = first_run(input);
        job.query.sql = sql.to_owned();
        let (kind, message) = failure(&job);
        assert_eq!(kind, Failure::Engine);
        assert_denied(&message);
    }
}

#[test]
fn the_engine_disables_automatic_extensions_and_refuses_install() {
    let engine = Engine::open(MEMORY).unwrap();
    let flags = |sql| {
        let mut rows = engine.select(sql).unwrap();
        json!(rows.next_chunk().unwrap().unwrap())
    };
    // These settings already apply while the worker stages the input.
    let settings = "SELECT current_setting('autoinstall_known_extensions'),
                           current_setting('autoload_known_extensions')";
    assert_eq!(flags(settings), json!([[false, false]]));
    engine.lock_down().unwrap();
    let settings = "SELECT current_setting('enable_external_access'),
                           current_setting('lock_configuration')";
    assert_eq!(flags(settings), json!([[false, true]]));
    let sql = "INSTALL httpfs FROM 'http://127.0.0.1:0'";
    let fault = engine.execute(sql).unwrap_err();
    assert_eq!(fault.failure, Failure::Engine);
    assert_denied(&fault.message);
}

#[test]
fn a_fifo_is_rejected_without_waiting_for_a_writer() {
    let folder = Folder::new();
    let mut job = first_run("pings.csv");
    let path = folder.path("pipe.csv");
    let made = Command::new("mkfifo").arg(&path).status().unwrap();
    assert!(made.success());
    job.input.path.clone_from(&path);
    let (sender, receiver) = mpsc::channel();
    let worker = thread::spawn(move || sender.send(failure(&job)).unwrap());
    let reply = receiver.recv_timeout(Duration::from_secs(5));
    if reply.is_err() {
        // On Linux opening both ends wakes a blocked reader on regression.
        let _both = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .unwrap();
        worker.join().unwrap();
        panic!("the worker did not reject the FIFO before opening it");
    }
    worker.join().unwrap();
    let (kind, message) = reply.unwrap();
    assert_eq!(kind, Failure::Engine);
    assert_eq!(message, "the input is not a regular file");
}

#[test]
fn failed_replies_keep_the_category_without_quoting_csv_data() {
    let folder = Folder::new();
    let mut job = first_run("pings.csv");
    for (input, expected) in [
        ("lon,lat\nprivate_marker,45\n", Failure::Schema),
        (
            "lon,lat,private_marker,private_marker\n40,45,a,b\n",
            Failure::DuplicateHeader,
        ),
    ] {
        job.input.path = folder.write("input.csv", input);
        let fault = run_fixture(&job).unwrap_err();
        assert!(fault.message.contains("private_marker"));
        assert_eq!(
            json!(crate::failed_reply(fault)),
            json!({"Failed": {"failure": expected, "message": ""}})
        );
    }
}

#[test]
fn the_worker_enforces_its_own_snapshot_ceiling() {
    let folder = Folder::new();
    let mut job = first_run("pings.csv");
    job.max_input_bytes = u64::MAX;
    job.input.path = folder.path("sparse.csv");
    // A sparse file tests the size check without staging 256 MiB of rows.
    let bytes = MAX_SNAPSHOT_BYTES + 1;
    File::create(&job.input.path)
        .unwrap()
        .set_len(bytes)
        .unwrap();
    let fault = run_fixture(&job).unwrap_err();
    assert_eq!(
        json!(crate::failed_reply(fault)),
        json!({"Failed": {"failure": {"InputSize": {"bytes": bytes}}, "message": ""}})
    );
}
