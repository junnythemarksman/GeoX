//! Seal one bounded copy before parsing any rows. Comparing metadata can
//! detect ordinary edits during copying, but cannot guarantee that every
//! source byte came from the same instant.

use std::fs::{File, Metadata};
use std::io::{self, Read, Write};
use std::os::fd::RawFd;
use std::os::unix::fs::MetadataExt;

use geox::job::Input;

use crate::fault::{Fault, Outcome};

const SEALS: i32 = libc::F_SEAL_WRITE | libc::F_SEAL_GROW | libc::F_SEAL_SHRINK | libc::F_SEAL_SEAL;

pub(super) fn copy(input: &Input, source: File, initial: &Metadata) -> Outcome<File> {
    let Some(fd) = input
        .snapshot_fd
        .filter(|fd| *fd >= 3 && Some(*fd) != input.inherited_fd)
    else {
        return Err(Fault::engine(
            "the job has no private input copy descriptor",
        ));
    };
    // SAFETY: F_GET_SEALS only takes an integer fd. Invalid numbers fail.
    if unsafe { libc::fcntl(fd, libc::F_GET_SEALS) } != libc::F_SEAL_EXEC {
        return Err(Fault::engine(
            "the input copy requires a non-executable sealable file",
        ));
    }
    let failed = |error| Fault::engine(format!("cannot copy the input: {error}"));
    let file = File::open(format!("/proc/self/fd/{fd}")).map_err(failed)?;
    let metadata = file.metadata().map_err(failed)?;
    if !metadata.is_file() || metadata.nlink() != 0 || metadata.len() != 0 {
        return Err(Fault::engine("the input copy must be empty and anonymous"));
    }

    let mut bounded = source.take(initial.len());
    let copied = io::copy(&mut bounded, &mut Writer(fd)).map_err(failed)?;
    let after = bounded.into_inner().metadata().map_err(failed)?;
    if copied != initial.len()
        || initial.len() != after.len()
        || initial.ctime() != after.ctime()
        || initial.ctime_nsec() != after.ctime_nsec()
    {
        return Err(Fault::engine("the input changed while it was copied"));
    }

    // SAFETY: F_ADD_SEALS takes one integer mask. Both calls refer to
    // the inherited descriptor used by Writer above.
    let sealed = unsafe {
        libc::fcntl(fd, libc::F_ADD_SEALS, SEALS) == 0
            && libc::fcntl(fd, libc::F_GET_SEALS) == SEALS | libc::F_SEAL_EXEC
    };
    if !sealed || file.metadata().map_err(failed)?.len() != copied {
        return Err(Fault::engine("cannot seal the input copy"));
    }
    Ok(file)
}

/// A job supplies a number, not Rust ownership of an fd. Write through the
/// syscall without constructing an owning File from untrusted input.
struct Writer(RawFd);

impl Write for Writer {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        // SAFETY: bytes is readable for the whole call. Invalid fds fail.
        let result = unsafe { libc::write(self.0, bytes.as_ptr().cast(), bytes.len()) };
        if result < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(result as usize)
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
