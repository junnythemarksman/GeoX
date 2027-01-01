//! Publish a run's output only if no entry occupies the selected name.
//!
//! Stage on the destination filesystem without a directory entry. Linking the
//! staged inode to a single filename in the pinned directory is the commit.
//! Never fall back to a named temporary file or an overwriting rename.
//!
//! A directory descriptor follows its directory across a rename. Rechecking
//! the directory catches a move before the check, but cannot guarantee that
//! its ancestry stays fixed through publication. A project requiring that
//! guarantee must restrict concurrent changes to the directory tree.

use std::ffi::CString;
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

pub(crate) struct FreshOutput {
    project_path: PathBuf,
    project: File,
    parent: File,
    relative_parent: PathBuf,
    name: CString,
}

impl FreshOutput {
    /// Pin the approved parent before the worker starts. The caller checks
    /// the original output spelling, including a possible final symlink.
    pub(crate) fn prepare(project: &Path, resolved: &Path) -> io::Result<Self> {
        let relative = resolved
            .strip_prefix(project)
            .map_err(|_| io::ErrorKind::InvalidInput)?;
        let name = relative.file_name().ok_or(io::ErrorKind::InvalidInput)?;
        let name = CString::new(name.as_bytes())?;
        let relative_parent = relative
            .parent()
            .ok_or(io::ErrorKind::InvalidInput)?
            .to_owned();
        let project_path = project.to_owned();
        let project = directory(libc::AT_FDCWD, project, false)?;
        let parent = directory(project.as_raw_fd(), &relative_parent, true)?;

        // Even a dangling symlink occupies the filename. Do not open a device
        // or block on a pipe if another process created one.
        // SAFETY: parent is open and name is a live, NUL-terminated component.
        let fd = unsafe {
            libc::openat(
                parent.as_raw_fd(),
                name.as_ptr(),
                libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd >= 0 {
            // SAFETY: the successful openat returned a new descriptor.
            drop(unsafe { File::from_raw_fd(fd) });
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::NotFound {
            return Err(error);
        }
        Ok(Self {
            project_path,
            project,
            parent,
            relative_parent,
            name,
        })
    }

    fn check_directories(&self) -> io::Result<()> {
        let current_project = directory(libc::AT_FDCWD, &self.project_path, false)?;
        let current_parent = directory(current_project.as_raw_fd(), &self.relative_parent, true)?;
        for (current, pinned) in [
            (&current_project, &self.project),
            (&current_parent, &self.parent),
        ] {
            let current = current.metadata()?;
            let pinned = pinned.metadata()?;
            if (current.dev(), current.ino()) != (pinned.dev(), pinned.ino()) {
                return Err(io::Error::other("output directory changed"));
            }
        }
        Ok(())
    }

    pub(crate) fn publish_if(
        self,
        contents: &[u8],
        proceed: impl FnOnce() -> bool,
    ) -> io::Result<bool> {
        self.check_directories()?;
        // Request owner-only access at creation, before writing any records.
        // SAFETY: parent is a directory, "." is terminated, and O_TMPFILE
        // takes the same mode argument as O_CREAT.
        let fd = unsafe {
            libc::openat(
                self.parent.as_raw_fd(),
                c".".as_ptr(),
                libc::O_TMPFILE | libc::O_WRONLY | libc::O_CLOEXEC,
                0o600 as libc::mode_t,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: openat returned a new owned descriptor. Dropping it before
        // linkat removes the unnamed file, including on cancellation.
        let mut staged = unsafe { File::from_raw_fd(fd) };
        staged.write_all(contents)?;
        staged.sync_all()?;
        // This procfs spelling lets unprivileged users link an O_TMPFILE
        // without the capability required for AT_EMPTY_PATH.
        let source = CString::new(format!("/proc/self/fd/{}", staged.as_raw_fd()))?;
        self.check_directories()?;
        if !proceed() {
            return Ok(false);
        }
        // SAFETY: both strings and descriptors are live. AT_SYMLINK_FOLLOW
        // applies only to the source. An occupied destination fails atomically.
        let linked = unsafe {
            libc::linkat(
                libc::AT_FDCWD,
                source.as_ptr(),
                self.parent.as_raw_fd(),
                self.name.as_ptr(),
                libc::AT_SYMLINK_FOLLOW,
            )
        };
        if linked < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(true)
    }
}

/// Only the initial canonical project path may be absolute. Descendants
/// cannot cross a mount point, including a bind mount, or follow a link.
fn directory(base: RawFd, path: &Path, beneath: bool) -> io::Result<File> {
    let path = if path.as_os_str().is_empty() {
        Path::new(".")
    } else {
        path
    };
    let path = CString::new(path.as_os_str().as_bytes())?;
    // SAFETY: open_how consists of integer fields and requires zeroed extensions.
    let mut how: libc::open_how = unsafe { std::mem::zeroed() };
    how.flags = (libc::O_PATH | libc::O_DIRECTORY | libc::O_CLOEXEC) as u64;
    how.resolve = libc::RESOLVE_NO_SYMLINKS | libc::RESOLVE_NO_MAGICLINKS;
    if beneath {
        how.resolve |= libc::RESOLVE_BENEATH | libc::RESOLVE_NO_XDEV;
    }
    // SAFETY: path and how are initialized and live through the syscall.
    let fd = unsafe {
        libc::syscall(
            libc::SYS_openat2,
            base,
            path.as_ptr(),
            &how,
            std::mem::size_of_val(&how),
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: a successful openat2 returns a new owned file descriptor.
    Ok(unsafe { File::from_raw_fd(fd as RawFd) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;

    fn project(case: &str) -> PathBuf {
        let name = format!("geox-fresh-{case}-{}", std::process::id());
        let root = std::env::temp_dir().canonicalize().unwrap().join(name);
        fs::create_dir(&root).unwrap();
        root
    }

    #[test]
    fn staging_and_cancellation_create_no_directory_entry() {
        let root = project("stage");
        let path = root.join(format!(".geox-{}-0.tmp", std::process::id()));
        for commit in [false, true] {
            let output = FreshOutput::prepare(&root, &path).unwrap();
            let published = output
                .publish_if(b"complete", || {
                    assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
                    commit
                })
                .unwrap();
            assert_eq!(published, commit);
            assert_eq!(fs::read_dir(&root).unwrap().count(), usize::from(commit));
        }
        assert_eq!(fs::read(path).unwrap(), b"complete");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_competing_creator_keeps_the_name_including_a_dangling_link() {
        let root = project("compete");
        let path = root.join("result");
        for link in [false, true] {
            let output = FreshOutput::prepare(&root, &path).unwrap();
            let error = output
                .publish_if(b"new", || {
                    if link {
                        symlink("missing", &path).unwrap();
                    } else {
                        fs::write(&path, b"competitor").unwrap();
                    }
                    true
                })
                .unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
            let error = FreshOutput::prepare(&root, &path).err().unwrap();
            assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
            if link {
                assert_eq!(fs::read_link(&path).unwrap(), Path::new("missing"));
            } else {
                assert_eq!(fs::read(&path).unwrap(), b"competitor");
            }
            fs::remove_file(&path).unwrap();
            assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        }
        fs::remove_dir(root).unwrap();
    }

    #[test]
    fn changing_the_parent_cannot_redirect_the_link() {
        let root = project("move");
        let out = root.join("out");
        let moved = root.join("moved");
        let path = out.join("result");
        fs::create_dir(&out).unwrap();
        for link in [false, true] {
            let output = FreshOutput::prepare(&root, &path).unwrap();
            fs::rename(&out, &moved).unwrap();
            if link {
                symlink(".", &out).unwrap();
            } else {
                fs::create_dir(&out).unwrap();
            }
            let result = output.publish_if(b"new", || true);
            assert!(result.is_err());
            assert!(!path.exists());
            assert_eq!(fs::read_dir(&moved).unwrap().count(), 0);
            if link {
                assert!(FreshOutput::prepare(&root, &path).is_err());
                fs::remove_file(&out).unwrap();
            } else {
                fs::remove_dir(&out).unwrap();
            }
            fs::rename(&moved, &out).unwrap();
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_swap_after_the_last_check_cannot_redirect_to_the_replacement() {
        let root = project("last-swap");
        let out = root.join("out");
        let moved = root.join("moved");
        fs::create_dir(&out).unwrap();
        let output = FreshOutput::prepare(&root, &out.join("result")).unwrap();
        let published = output
            .publish_if(b"new", || {
                fs::rename(&out, &moved).unwrap();
                symlink(".", &out).unwrap();
                true
            })
            .unwrap();
        // The descriptor refers to the same directory after it moves.
        assert!(published);
        assert_eq!(fs::read(moved.join("result")).unwrap(), b"new");
        assert!(!out.join("result").exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn exactly_one_competing_publisher_commits_its_complete_file() {
        let root = project("simultaneous");
        let path = root.join("result");
        let (send_one, recv_one) = std::sync::mpsc::channel();
        let (send_two, recv_two) = std::sync::mpsc::channel();
        let publish =
            |byte, send: std::sync::mpsc::Sender<()>, recv: std::sync::mpsc::Receiver<()>| {
                let output = FreshOutput::prepare(&root, &path).unwrap();
                output.publish_if(&vec![byte; 131_072], || {
                    assert!(!path.exists());
                    send.send(()).unwrap();
                    recv.recv_timeout(std::time::Duration::from_secs(4))
                        .unwrap();
                    true
                })
            };
        let winner = std::thread::scope(|scope| {
            let one = scope.spawn(|| publish(1, send_one, recv_two));
            let two = scope.spawn(|| publish(2, send_two, recv_one));
            match (one.join().unwrap(), two.join().unwrap()) {
                (Ok(true), Err(error)) if error.kind() == io::ErrorKind::AlreadyExists => 1,
                (Err(error), Ok(true)) if error.kind() == io::ErrorKind::AlreadyExists => 2,
                outcomes => panic!("{outcomes:?}"),
            }
        });
        assert_eq!(fs::read(path).unwrap(), vec![winner; 131_072]);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_short_write_leaves_no_visible_file() {
        // Isolate the process-wide file size limit and signal disposition.
        const CHILD: &str = "GEOX_TEST_SHORT_WRITE";
        if std::env::var_os(CHILD).is_none() {
            // Pipes let the test runner print even if the outer suite's
            // stdout is a regular log file larger than the new size limit.
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .arg("a_short_write_leaves_no_visible_file")
                .env(CHILD, "1")
                .output()
                .unwrap();
            assert!(result.status.success(), "{result:?}");
            return;
        }
        let root = project("short-write");
        let output = FreshOutput::prepare(&root, &root.join("new")).unwrap();
        let limit = libc::rlimit {
            rlim_cur: 3,
            rlim_max: 3,
        };
        // SAFETY: only this dedicated test child changes these process settings.
        unsafe {
            assert_ne!(libc::signal(libc::SIGXFSZ, libc::SIG_IGN), libc::SIG_ERR);
            assert_eq!(libc::setrlimit(libc::RLIMIT_FSIZE, &limit), 0);
        }
        let error = output
            .publish_if(b"too large", || panic!("staging must fail"))
            .unwrap_err();
        assert_eq!(error.raw_os_error(), Some(libc::EFBIG));
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        fs::remove_dir(root).unwrap();
    }
}
