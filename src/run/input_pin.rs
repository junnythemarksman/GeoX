//! Pins a validated input inside the project without following changed links.

use std::fs::{File, Metadata};
use std::io;
use std::path::Path;

/// Reopen the resolved input relative to a pinned project directory. The
/// expected metadata was obtained through the originally declared spelling.
#[cfg(target_os = "linux")]
pub(super) fn open(project: &Path, path: &Path, expected: &Metadata) -> io::Result<File> {
    use std::ffi::CString;
    use std::os::unix::{ffi::OsStrExt, fs::MetadataExt, io::AsRawFd, io::FromRawFd};

    #[repr(C)]
    struct OpenHow {
        flags: u64,
        mode: u64,
        resolve: u64,
    }
    const RESOLVE_NO_XDEV: u64 = 0x01;
    const RESOLVE_NO_MAGICLINKS: u64 = 0x02;
    const RESOLVE_NO_SYMLINKS: u64 = 0x04;
    const RESOLVE_BENEATH: u64 = 0x08;

    let relative = path.strip_prefix(project).map_err(|_| {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            "input is outside the project",
        )
    })?;
    if relative.as_os_str().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "input is the project directory",
        ));
    }
    let root_path = CString::new(project.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "project path contains NUL"))?;
    let root_how = OpenHow {
        flags: (libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC) as u64,
        mode: 0,
        resolve: RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS,
    };
    // SAFETY: the path and open_how remain live throughout the syscall.
    let root_fd = unsafe {
        libc::syscall(
            libc::SYS_openat2,
            libc::AT_FDCWD,
            root_path.as_ptr(),
            &root_how,
            std::mem::size_of::<OpenHow>(),
        )
    };
    if root_fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: openat2 returned a newly owned descriptor.
    let root = unsafe { File::from_raw_fd(root_fd as i32) };
    let relative = CString::new(relative.as_os_str().as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "input path contains NUL"))?;
    let how = OpenHow {
        flags: (libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC) as u64,
        mode: 0,
        resolve: RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS | RESOLVE_NO_XDEV,
    };
    // SAFETY: the directory fd, NUL-terminated path and open_how live for the
    // syscall. A nonnegative result is a new owned descriptor.
    let fd = unsafe {
        libc::syscall(
            libc::SYS_openat2,
            root.as_raw_fd(),
            relative.as_ptr(),
            &how,
            std::mem::size_of::<OpenHow>(),
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: openat2 returned a newly owned descriptor.
    let mut file = unsafe { File::from_raw_fd(fd as i32) };
    if file.as_raw_fd() < 3 {
        // SAFETY: file is live; fcntl returns a new descriptor on success.
        let duplicate = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 3) };
        if duplicate < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the successful fcntl returned a new owned descriptor.
        file = unsafe { File::from_raw_fd(duplicate) };
    }
    let actual = file.metadata()?;
    if !actual.is_file() || actual.dev() != expected.dev() || actual.ino() != expected.ino() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "input changed during validation",
        ));
    }
    Ok(file)
}

#[cfg(not(target_os = "linux"))]
pub(super) fn open(_: &Path, _: &Path, _: &Metadata) -> io::Result<File> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "input pinning requires Linux",
    ))
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    #[test]
    fn input_pin_rejects_changed_identity_and_symlink_replacements() {
        let root = std::env::temp_dir().join(format!("geox-pin-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let path = root.join("input.csv");
        let replacement = root.join("replacement.csv");
        fs::write(&path, "first").unwrap();
        fs::write(&replacement, "second").unwrap();
        let metadata = fs::metadata(&path).unwrap();
        assert!(open(&root, &path, &metadata)
            .unwrap()
            .metadata()
            .unwrap()
            .is_file());
        fs::rename(&replacement, &path).unwrap();
        assert!(open(&root, &path, &metadata).is_err());
        fs::remove_file(&path).unwrap();
        symlink("/etc/passwd", &path).unwrap();
        assert!(open(&root, &path, &metadata).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
