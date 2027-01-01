//! Helpers for exercising the actual sandbox and worker pipes without DuckDB.
use std::ffi::CString;
use std::fs::{self, File};
use std::io::Write;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::thread;

use super::MUST_NOT_START;

/// Install a stand-alone worker with a length-delimited response at the end
/// of its executable. A separate installer avoids racing concurrent forks
/// that would temporarily inherit an open writer to the executable.
pub(super) fn worker(directory: &Path, body: &str) -> PathBuf {
    if body == MUST_NOT_START {
        // Launch would give GX-RUN-002 instead of the expected preflight failure.
        return directory.join("missing-worker");
    }
    static BINARY: OnceLock<PathBuf> = OnceLock::new();
    let binary = BINARY.get_or_init(|| {
        let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("reply-worker");
        let status = Command::new("rustc")
            .args([
                "--edition=2021",
                "-Cstrip=symbols",
                "tests/support/reply_worker.rs",
                "-o",
            ])
            .arg(&path)
            .status()
            .unwrap();
        assert!(status.success());
        path
    });
    let configured = directory.join("configured-worker");
    let worker = directory.join("fake-worker");
    let mut file = File::create(&configured).unwrap();
    std::io::copy(&mut File::open(binary).unwrap(), &mut file).unwrap();
    file.write_all(body.as_bytes()).unwrap();
    file.write_all(&(body.len() as i64).to_le_bytes()).unwrap();
    drop(file);
    let status = Command::new("install")
        .args(["-m", "755"])
        .arg(configured)
        .arg(&worker)
        .status()
        .unwrap();
    assert!(status.success());
    worker
}

pub(super) fn watch(path: &Path) -> OwnedFd {
    let path = CString::new(path.as_os_str().as_encoded_bytes()).unwrap();
    // SAFETY: inotify_init1 takes only a flag.
    let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
    assert!(fd >= 0);
    // SAFETY: a successful inotify_init1 returned a new descriptor.
    let watch = unsafe { OwnedFd::from_raw_fd(fd) };
    // SAFETY: the descriptor and path remain live for the call.
    assert!(unsafe { libc::inotify_add_watch(fd, path.as_ptr(), libc::IN_ACCESS) } >= 0);
    watch
}

pub(super) fn wait_for_read(watch: &OwnedFd) {
    let mut event = libc::pollfd {
        fd: watch.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: event is one initialized pollfd.
    let result = unsafe { libc::poll(&mut event, 1, 4000) };
    assert_eq!(result, 1, "worker never read its pinned input");
    assert_ne!(event.revents & libc::POLLIN, 0);
}

pub(super) fn child_of(process: u32, thread: u32) -> u32 {
    let children = fs::read_to_string(format!("/proc/{process}/task/{thread}/children")).unwrap();
    children.trim().parse().unwrap()
}

/// Run a host action between worker startup and reply. The worker observes
/// only the existence of a release marker via stat.
pub(super) fn during<T>(
    input: &Path,
    directory: &Path,
    change: impl FnOnce() + Send,
    run: impl FnOnce() -> T,
) -> T {
    let watch = watch(input);
    thread::scope(|scope| {
        let observer = scope.spawn(move || {
            wait_for_read(&watch);
            change();
            fs::write(directory.join("fake-worker.resume"), []).unwrap();
        });
        let value = run();
        observer.join().unwrap();
        value
    })
}
