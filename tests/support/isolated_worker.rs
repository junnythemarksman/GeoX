//! Test-only worker built with rustc. It emits one synthetic status row through
//! the normal protocol. Socket checks never connect, bind or transmit data.
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

// Linux x86-64 constants. The helper builds with rustc and std alone.
const AF_INET: i32 = 2;
const AF_INET6: i32 = 10;
const SOCK_STREAM: i32 = 1;
const SOCK_DGRAM: i32 = 2;
const EPERM: i32 = 1;
const EBADF: i32 = 9;
const F_ADD_SEALS: i32 = 1033;
const F_GET_SEALS: i32 = 1034;
const F_SEAL_EXEC: i32 = 0x20;
const CONTENT_SEALS: i32 = 0x0f; // SEAL | SHRINK | GROW | WRITE
const RLIMIT_FSIZE: i32 = 1;
const RLIMIT_CORE: i32 = 4;
const RLIMIT_NOFILE: i32 = 7;
const RLIMIT_AS: i32 = 9;
const INPUT: &[u8] = b"probe\napproved\n";

unsafe extern "C" {
    fn socket(domain: i32, kind: i32, protocol: i32) -> i32;
    fn read(fd: i32, buffer: *mut u8, count: usize) -> isize;
    fn write(fd: i32, buffer: *const u8, count: usize) -> isize;
    fn lseek(fd: i32, offset: i64, whence: i32) -> i64;
    fn fcntl(fd: i32, command: i32, ...) -> i32;
    fn getrlimit(resource: i32, limits: *mut u64) -> i32;
    fn memfd_create(name: *const std::ffi::c_char, flags: u32) -> i32;
}

fn denied<T>(attempt: io::Result<T>) -> bool {
    attempt.is_err_and(|e| e.kind() == io::ErrorKind::PermissionDenied)
}

fn socket_denied(domain: i32, kind: i32) -> bool {
    // SAFETY: socket takes integer arguments only. Any unexpected successful
    // descriptor dies with this one-shot helper.
    unsafe {
        socket(domain, kind, 0) == -1 && io::Error::last_os_error().raw_os_error() == Some(EPERM)
    }
}

fn unreadable_descriptor(fd: i32) -> bool {
    let mut byte = 0;
    // SAFETY: the buffer is writable for one byte. EBADF is expected for
    // closed descriptors and for O_PATH handles.
    unsafe {
        read(fd, &mut byte, 1) == -1 && io::Error::last_os_error().raw_os_error() == Some(EBADF)
    }
}

fn limited(resource: i32, ceiling: u64) -> bool {
    // Linux x86-64 struct rlimit contains the soft and hard 64-bit limits.
    let mut limits = [u64::MAX; 2];
    // SAFETY: the output buffer has room for both limits.
    unsafe {
        getrlimit(resource, limits.as_mut_ptr()) == 0
            && limits[0] <= limits[1]
            && limits[1] <= ceiling
    }
}

fn private_copy(fd: i32, input: i32) -> bool {
    let path = format!("/proc/self/fd/{fd}");
    if fd < 3
        || fd == input
        || !fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() == 0 && m.nlink() == 0)
    {
        return false;
    }
    // SAFETY: memfd_create takes a terminated name. The fcntl commands
    // require only integer arguments. INPUT is valid for both write calls.
    unsafe {
        memfd_create(c"not-authorized".as_ptr(), 0) == -1
            && io::Error::last_os_error().raw_os_error() == Some(EPERM)
            && fcntl(input, F_GET_SEALS) == -1
            && io::Error::last_os_error().raw_os_error() == Some(EPERM)
            && fcntl(fd, F_GET_SEALS) == F_SEAL_EXEC
            && write(fd, INPUT.as_ptr(), INPUT.len()) == INPUT.len() as isize
            && fcntl(fd, F_ADD_SEALS, CONTENT_SEALS) == 0
            && fcntl(fd, F_GET_SEALS) == F_SEAL_EXEC | CONTENT_SEALS
            && lseek(fd, 0, 0) == 0
            && write(fd, INPUT.as_ptr(), 1) == -1
            && io::Error::last_os_error().raw_os_error() == Some(EPERM)
            && fs::read(&path).is_ok_and(|bytes| bytes == INPUT)
    }
}

fn main() {
    let mut job = String::new();
    io::stdin().read_to_string(&mut job).unwrap();
    // Only read integer fields from the CLI's compact JSON.
    let integer = |key: &str| -> i32 {
        let value = job.split_once(key).unwrap().1;
        let end = value.find(|c: char| !c.is_ascii_digit()).unwrap();
        value[..end].parse().unwrap()
    };
    let fd = integer("\"inherited_fd\":");
    let snapshot = integer("\"snapshot_fd\":");
    let max_input = integer("\"max_input_bytes\":") as u64;
    let input = format!("/proc/self/fd/{fd}");
    let approved_input = || fs::read(&input).is_ok_and(|data| data == INPUT);
    let approved = approved_input();
    if job.contains("\"preview_limit\":2") {
        // The parent-death test observes the read before terminating the CLI.
        thread::sleep(Duration::from_secs(10));
        return;
    }
    let sibling = env!("GEOX_TEST_SIBLING");
    let mut still_pinned = true;
    if job.contains("\"preview_limit\":3") {
        // A rename over the original input unlinks its inode. Wait for that
        // exact transition before reopening via the inherited descriptor.
        let start = Instant::now();
        while fs::metadata(&input).unwrap().nlink() != 0 {
            assert!(start.elapsed() < Duration::from_secs(4));
            thread::sleep(Duration::from_millis(5));
        }
        let replacement = Path::new(sibling).with_file_name("pings.csv");
        still_pinned = approved_input() && denied(File::open(replacement));
    }
    let tighter = job.contains("\"preview_limit\":4");
    let probes = [
        (
            "GEOS access",
            !Path::new(env!("GEOX_TEST_GEOS")).exists()
                || File::open(env!("GEOX_TEST_GEOS")).is_ok() == job.contains("Polygon<"),
        ),
        ("private copy", private_copy(snapshot, fd)),
        ("core limit", limited(RLIMIT_CORE, 0)),
        (
            "file size limit",
            limited(RLIMIT_FSIZE, if tighter { 4096 } else { max_input }),
        ),
        (
            "file descriptor limit",
            limited(RLIMIT_NOFILE, if tighter { 128 } else { 256 }),
        ),
        (
            "address space limit",
            limited(RLIMIT_AS, if tighter { 1 << 30 } else { 4 << 30 }),
        ),
        ("pinned input", still_pinned),
        (
            "approved input",
            approved && job.contains(&format!("\"path\":\"{input}\"")),
        ),
        (
            "read only",
            denied(OpenOptions::new().write(true).open(input)),
        ),
        ("sibling read", denied(File::open(sibling))),
        (
            "sibling write",
            denied(OpenOptions::new().write(true).open(sibling)),
        ),
        (
            "new file",
            denied(File::create_new(format!("{sibling}.new"))),
        ),
        ("environment", std::env::vars_os().next().is_none()),
        // DuckDB needs the worker's own cgroup membership. Other procfs
        // files, including another process's membership, remain private.
        ("membership", File::open("/proc/self/cgroup").is_ok()),
        (
            "other membership",
            denied(File::open(env!("GEOX_TEST_CGROUP"))),
        ),
        ("status", denied(File::open("/proc/self/status"))),
        ("proc environment", denied(File::open("/proc/self/environ"))),
        (
            "controllers",
            denied(File::open("/sys/fs/cgroup/cgroup.controllers")),
        ),
        ("extra descriptor", unreadable_descriptor(77)),
        ("input descriptor", unreadable_descriptor(fd)),
        ("IPv4 stream", socket_denied(AF_INET, SOCK_STREAM)),
        ("IPv4 datagram", socket_denied(AF_INET, SOCK_DGRAM)),
        ("IPv6 stream", socket_denied(AF_INET6, SOCK_STREAM)),
        ("IPv6 datagram", socket_denied(AF_INET6, SOCK_DGRAM)),
        ("threads", denied(thread::Builder::new().spawn(|| {}))),
    ];
    let status = probes
        .iter()
        .find(|(_, ok)| !ok)
        .map_or("ok", |(name, _)| name);
    let digest = env!("GEOX_TEST_INPUT_HASH");
    println!(
        r#"{{"Done":{{"rows":[["{status}"]],"output_rows":1,"input_rows":1,"processed_rows":1,
        "groups":null,"provenance":{{"input_bytes":15,"input_hash":"{digest}",
        "worker":"probe","duckdb":"probe","h3o":"probe"}}}}}}"#
    );
}
