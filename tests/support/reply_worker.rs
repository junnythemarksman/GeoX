//! Test-only worker for protocol and lifecycle tests. The test installs a
//! private copy with an embedded response, so it needs no environment access
//! or auxiliary files. All replies travel through the production pipes.
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::thread;
use std::time::{Duration, Instant};

fn response() -> String {
    let mut executable = File::open("/proc/self/exe").unwrap();
    let mut length = [0; 8];
    executable.seek(SeekFrom::End(-8)).unwrap();
    executable.read_exact(&mut length).unwrap();
    let length = i64::from_le_bytes(length);
    executable.seek(SeekFrom::End(-8 - length)).unwrap();
    let mut text = String::new();
    executable
        .take(length as u64)
        .read_to_string(&mut text)
        .unwrap();
    text
}

fn main() {
    let text = response();
    let (mode, reply) = text.split_once('\n').unwrap_or(("reply", &text));
    if mode == "flood" {
        let bytes = vec![b' '; 1_000_000];
        io::stdout().write_all(&bytes).unwrap();
        io::stderr().write_all(&bytes).unwrap();
    }
    if mode == "no-read" {
        print!("{reply}");
        return;
    }
    let mut job = String::new();
    if mode == "blocked" {
        io::stdin().take(256).read_to_string(&mut job).unwrap();
    } else {
        io::stdin().read_to_string(&mut job).unwrap();
    }
    match mode {
        "join-right" | "join-left" | "join-delay" | "join-pin" => {
            let right = job.contains("\"zone_scan_for\":");
            let path = job
                .split_once("\"path\":\"")
                .unwrap()
                .1
                .split('"')
                .next()
                .unwrap();
            assert!(path.starts_with("/proc/self/fd/"));
            let expected = if right { "zones" } else { "lon,lat\n1,2\n" };
            assert_eq!(fs::read_to_string(path).unwrap(), expected);
            if (mode == "join-right" && right) || (mode == "join-left" && !right) {
                thread::sleep(Duration::from_secs(15));
            } else if mode == "join-delay" {
                thread::sleep(Duration::from_millis(320));
            } else if mode == "join-pin" && right {
                let release = std::env::current_exe().unwrap().with_extension("resume");
                let start = Instant::now();
                while !release.exists() {
                    assert!(start.elapsed() < Duration::from_secs(6));
                    thread::sleep(Duration::from_millis(2));
                }
                assert_eq!(fs::read_to_string(path).unwrap(), expected);
            }
            let (first, second) = reply.split_once('\n').unwrap();
            print!("{}", if right { first } else { second });
        }
        "failed" => std::process::exit(1),
        "missing-library" => std::process::exit(127),
        "echo" => print!("{job}"),
        "endless" => io::copy(&mut io::repeat(0), &mut io::stdout())
            .map(drop)
            .unwrap(),
        "bad-exit" => {
            println!("{reply}");
            std::process::exit(3);
        }
        "wait" | "blocked" | "closed" | "sent" | "pause" => {
            if mode == "sent" {
                println!("{reply}");
                io::stdout().flush().unwrap();
            }
            if matches!(mode, "closed" | "sent") {
                unsafe extern "C" {
                    fn close(fd: i32) -> i32;
                }
                // SAFETY: this process will not use stdout again.
                assert_eq!(unsafe { close(1) }, 0);
            }
            // The test observes this access to the pinned input. The worker
            // never needs to write a pid, a signal or a synchronization file.
            let path = job
                .split_once("\"path\":\"")
                .unwrap()
                .1
                .split('"')
                .next()
                .unwrap();
            assert!(path.starts_with("/proc/self/fd/"));
            assert!(!fs::read(path).unwrap().is_empty());
            if mode != "pause" {
                thread::sleep(Duration::from_secs(15));
                return;
            }
            let release = std::env::current_exe().unwrap().with_extension("resume");
            let start = Instant::now();
            while !release.exists() {
                assert!(start.elapsed() < Duration::from_secs(6));
                thread::sleep(Duration::from_millis(2));
            }
            print!("{reply}");
        }
        "reply" | "flood" => print!("{}", reply.replace("\"__JOB__\"", &job)),
        _ => panic!("unknown test mode"),
    }
}
