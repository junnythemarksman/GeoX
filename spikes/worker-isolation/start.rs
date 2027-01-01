//! Run inside the private mount namespace. Obtain the worker's O_PATH
//! descriptor from the read-only mount, never from the original host mount.

use std::fs;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;

// Linux x86-64 UAPI. This standalone bootstrap builds with rustc alone.
const O_PATH: i32 = 0o10000000;
const O_NOFOLLOW: i32 = 0o400000;

unsafe extern "C" {
    fn open(path: *const std::ffi::c_char, flags: i32, ...) -> i32;
}

fn main() -> io::Result<()> {
    let host = std::env::args_os()
        .nth(1)
        .expect("missing host fixture path");
    if !fs::metadata(host).is_err_and(|error| error.kind() == io::ErrorKind::NotFound) {
        return Err(io::Error::other("the original host path must be absent"));
    }
    // Bubblewrap consumes the mount fd. The only extra descriptor passed
    // through to this process is the memfd above 3. Fail if 3 is occupied.
    // SAFETY: the path is NUL terminated and neither flag needs a mode.
    let fd = unsafe { open(c"/input".as_ptr(), O_PATH | O_NOFOLLOW) };
    if fd != 3 || fs::read_link("/proc/self/fd/3")? != Path::new("/input") {
        return Err(io::Error::other("cannot pin /input on descriptor 3"));
    }
    Err(Command::new("/worker").exec())
}
