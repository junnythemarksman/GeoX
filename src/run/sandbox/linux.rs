//! Linux x86-64 with Landlock ABI 3 or later, seccomp and close_range.
//! The executable, loader and libraries are trusted installation files.
//! Landlock restricts file contents. It does not hide path metadata.

use std::fs::{File, OpenOptions};
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Component, Path};
use std::process::{Child, Command, Stdio};

mod filter;

pub(in crate::run) fn spawn(
    worker: &Path,
    input: &File,
    max_bytes: u64,
    spatial_join: bool,
) -> io::Result<(Child, File)> {
    let fd = input.as_raw_fd();
    if fd < 3 || !worker.is_absolute() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    // The input descriptor must not carry pre-existing I/O rights.
    // SAFETY: fd is live and F_GETFL takes no third argument.
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 || flags & libc::O_PATH == 0 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let ruleset = file_policy(worker, input, spatial_join)?;
    // memfd_create is unavailable inside the sandbox. Only this empty,
    // non-executable file can receive the bounded input copy.
    let flags = libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING | libc::MFD_NOEXEC_SEAL;
    // SAFETY: the name is terminated and a successful call returns a new fd.
    let copy_fd =
        check(unsafe { libc::memfd_create(c"geox-input".as_ptr(), flags).into() })? as i32;
    // SAFETY: ownership transfers from the successful memfd_create above.
    let snapshot = unsafe { File::from_raw_fd(copy_fd) };
    if copy_fd < 3 || max_bytes > crate::job::MAX_SNAPSHOT_BYTES {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut instructions = filter::program(copy_fd);
    let parent = std::process::id();
    let mut command = Command::new(worker);
    command
        .env_clear()
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());

    // SAFETY: Only raw system calls and errno checks in the child. All
    // allocation and policy construction took place before the fork. The
    // parent's input and the captured ruleset remain live through spawn.
    unsafe {
        command.pre_exec(move || {
            // Preserve the standard library's exec error pipe up to exec.
            // Only the input and private copy survive alongside stdio.
            check(libc::syscall(
                libc::SYS_close_range,
                3u32,
                u32::MAX,
                libc::CLOSE_RANGE_CLOEXEC,
            ))?;
            check(libc::fcntl(fd, libc::F_SETFD, 0).into())?;
            check(libc::fcntl(copy_fd, libc::F_SETFD, 0).into())?;
            check(libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL, 0, 0, 0).into())?;
            if libc::getppid() as u32 != parent {
                return Err(io::Error::from_raw_os_error(libc::ESRCH));
            }
            cap_limit(libc::RLIMIT_CORE, 0)?;
            cap_limit(libc::RLIMIT_AS, 4 << 30)?;
            cap_limit(libc::RLIMIT_NOFILE, 256)?;
            cap_limit(libc::RLIMIT_FSIZE, max_bytes)?;
            check(libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0).into())?;
            // This specific procfs inode only exists after fork. DuckDB
            // reads it to discover the process's CPU and memory limits.
            let group = check(
                libc::open(
                    c"/proc/self/cgroup".as_ptr(),
                    libc::O_PATH | libc::O_CLOEXEC | libc::O_NOFOLLOW,
                )
                .into(),
            )? as i32;
            check_filesystem(group, libc::PROC_SUPER_MAGIC)?;
            let mut metadata = MaybeUninit::uninit();
            check(libc::fstat(group, metadata.as_mut_ptr()).into())?;
            if metadata.assume_init().st_mode & libc::S_IFMT != libc::S_IFREG {
                return Err(io::Error::from_raw_os_error(libc::EINVAL));
            }
            add_rule(&ruleset, group, READ_FILE)?;
            check(libc::close(group).into())?;
            check(libc::syscall(
                libc::SYS_landlock_restrict_self,
                ruleset.as_raw_fd(),
                0u32,
            ))?;
            let program = libc::sock_fprog {
                len: instructions.len() as u16,
                filter: instructions.as_mut_ptr(),
            };
            check(libc::syscall(
                libc::SYS_seccomp,
                libc::SECCOMP_SET_MODE_FILTER,
                0u32,
                &program,
            ))?;
            Ok(())
        });
    }
    Ok((command.spawn()?, snapshot))
}

/// Bound the whole worker's address space and descriptor table. Keep any
/// stricter operator limits. Called between fork and exec.
fn cap_limit(resource: libc::c_uint, ceiling: u64) -> io::Result<()> {
    let mut limits = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: the kernel writes to an initialized rlimit and reads it back.
    unsafe {
        check(libc::syscall(libc::SYS_getrlimit, resource, &mut limits))?;
        limits.rlim_cur = limits.rlim_cur.min(ceiling);
        limits.rlim_max = limits.rlim_max.min(ceiling);
        check(libc::syscall(libc::SYS_setrlimit, resource, &limits))?;
    }
    Ok(())
}

/// Never grant a regular host file in place of kernel runtime metadata.
fn check_filesystem(fd: i32, expected: libc::c_long) -> io::Result<()> {
    let mut info = MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: the syscall fills the statfs structure on success.
    check(unsafe { libc::syscall(libc::SYS_fstatfs, fd, info.as_mut_ptr()) })?;
    // SAFETY: success was checked above.
    if unsafe { info.assume_init() }.f_type != expected {
        return Err(io::Error::from_raw_os_error(libc::EINVAL));
    }
    Ok(())
}

fn check(result: libc::c_long) -> io::Result<libc::c_long> {
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(result)
    }
}

// Linux UAPI linux/landlock.h. ABI 3 added TRUNCATE, which is independent
// of WRITE_FILE. ABI 5 added IOCTL_DEV. No directories are granted.
const EXECUTE: u64 = 1;
const READ_FILE: u64 = 1 << 2;
const RULESET_VERSION: u32 = 1;
const PATH_BENEATH: u32 = 1;

#[repr(C, packed)]
struct PathBeneath {
    allowed_access: u64,
    parent_fd: i32,
}

fn file_policy(worker: &Path, input: &File, spatial_join: bool) -> io::Result<OwnedFd> {
    // SAFETY: a version query takes a null pointer and zero length.
    let abi = check(unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            std::ptr::null::<u64>(),
            0usize,
            RULESET_VERSION,
        )
    })?;
    if abi < 3 {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let handled_access_fs: u64 = if abi >= 5 { 0xffff } else { 0x7fff };
    // SAFETY: the first and only required field of landlock_ruleset_attr
    // is the u64 filesystem mask. The kernel copies exactly this many bytes.
    let fd = check(unsafe {
        libc::syscall(
            libc::SYS_landlock_create_ruleset,
            &handled_access_fs,
            size_of::<u64>(),
            0u32,
        )
    })?;
    // SAFETY: a successful create without the VERSION flag returns a new fd.
    let ruleset = unsafe { OwnedFd::from_raw_fd(fd as i32) };
    allow(&ruleset, input, READ_FILE)?;
    cgroup_limits(&ruleset)?;
    let runtime = |path: &Path, rights| {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH)
            .open(path)?;
        allow(&ruleset, &file, rights)
    };
    runtime(worker, READ_FILE | EXECUTE)?;
    runtime(
        Path::new("/lib64/ld-linux-x86-64.so.2"),
        READ_FILE | EXECUTE,
    )?;
    let lib = Path::new("/lib/x86_64-linux-gnu");
    for name in [
        "libgcc_s.so.1",
        "libstdc++.so.6",
        "libc.so.6",
        "libm.so.6",
        "libdl.so.2",
        "libpthread.so.0",
    ] {
        runtime(&lib.join(name), READ_FILE)?;
    }
    // Same build-time setting as worker/build.rs. Never consult the ambient
    // runtime environment or grant a whole library directory.
    if let Some(dir) = option_env!("GEOX_DUCKDB_LIB_DIR") {
        if !Path::new(dir).is_absolute() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        runtime(&Path::new(dir).join("libduckdb.so"), READ_FILE)?;
    } else if lib.join("libduckdb.so").try_exists()? {
        runtime(&lib.join("libduckdb.so"), READ_FILE)?;
    }
    if spatial_join {
        for path in [crate::spatial::GEOS_CORE, crate::spatial::GEOS_C].map(Path::new) {
            // An absent library gives a pre-scan capability diagnostic.
            if path.try_exists()? {
                runtime(path, READ_FILE)?;
            }
        }
    }
    Ok(ruleset)
}

/// The pinned DuckDB checks limits up the cgroup v2 hierarchy at startup,
/// even with explicit thread and memory settings. Grant just those files.
fn cgroup_limits(ruleset: &OwnedFd) -> io::Result<()> {
    let membership = std::fs::read_to_string("/proc/self/cgroup")?;
    let group = membership
        .lines()
        .find_map(|line| line.strip_prefix("0::/"))
        .map(Path::new)
        .ok_or(io::ErrorKind::Unsupported)?;
    if !group
        .components()
        .all(|p| matches!(p, Component::Normal(_)))
    {
        return Err(io::ErrorKind::Unsupported.into());
    }
    for ancestor in group.ancestors() {
        let directory = Path::new("/sys/fs/cgroup").join(ancestor);
        for name in ["cpu.max", "memory.max"] {
            let file = match OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_PATH | libc::O_NOFOLLOW)
                .open(directory.join(name))
            {
                Ok(file) => file,
                // A controller can be absent at this level.
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            check_filesystem(file.as_raw_fd(), libc::CGROUP2_SUPER_MAGIC)?;
            allow(ruleset, &file, READ_FILE)?;
        }
    }
    Ok(())
}

fn allow(ruleset: &OwnedFd, file: &File, rights: u64) -> io::Result<()> {
    // A rule for a directory would also grant access to its descendants.
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    add_rule(ruleset, file.as_raw_fd(), rights)
}

/// Also called between fork and exec. Use only the syscall and errno.
fn add_rule(ruleset: &OwnedFd, fd: i32, rights: u64) -> io::Result<()> {
    let rule = PathBeneath {
        allowed_access: rights,
        parent_fd: fd,
    };
    // SAFETY: both descriptors remain live and rule matches the packed
    // Linux landlock_path_beneath_attr layout.
    check(unsafe {
        libc::syscall(
            libc::SYS_landlock_add_rule,
            ruleset.as_raw_fd(),
            PATH_BENEATH,
            &rule,
            0u32,
        )
    })?;
    Ok(())
}
