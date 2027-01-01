//! Classic BPF on Linux x86-64. A matching allow rule returns immediately.
//! Unlisted operations fail with EPERM, including networking, io_uring,
//! process creation, tracing, file mutations and device controls.

use std::mem::offset_of;

use libc::{seccomp_data, sock_filter};

const AUDIT_ARCH_X86_64: u32 = 0xc000_003e;
const LOAD: u32 = libc::BPF_LD | libc::BPF_W | libc::BPF_ABS;
const EQ: u32 = libc::BPF_JMP | libc::BPF_JEQ | libc::BPF_K;
const BITS: u32 = libc::BPF_JMP | libc::BPF_JSET | libc::BPF_K;
const RETURN: u32 = libc::BPF_RET | libc::BPF_K;
const DENY: u32 = libc::SECCOMP_RET_ERRNO | libc::EPERM as u32;
const ALLOW: u32 = libc::SECCOMP_RET_ALLOW;

fn instruction(code: u32, k: u32, jt: u8, jf: u8) -> sock_filter {
    sock_filter {
        code: code as u16,
        jt,
        jf,
        k,
    }
}

pub(super) fn program(snapshot_fd: i32) -> Vec<sock_filter> {
    let args = offset_of!(seccomp_data, args) as u32;
    let mut rules = vec![
        instruction(LOAD, offset_of!(seccomp_data, arch) as u32, 0, 0),
        instruction(EQ, AUDIT_ARCH_X86_64, 1, 0),
        instruction(RETURN, libc::SECCOMP_RET_KILL_PROCESS, 0, 0),
        instruction(LOAD, offset_of!(seccomp_data, nr) as u32, 0, 0),
        // x32 shares the architecture value but uses bit 30 of the number.
        instruction(BITS, 1 << 30, 0, 1),
        instruction(RETURN, DENY, 0, 0),
        // openat(dirfd, path, flags, mode): forbid writable opens, creation,
        // truncation and O_PATH. Landlock checks the actual file.
        instruction(EQ, libc::SYS_openat as u32, 0, 4),
        instruction(LOAD, args + 2 * 8, 0, 0),
        instruction(
            BITS,
            (libc::O_ACCMODE | libc::O_CREAT | libc::O_TRUNC | libc::O_PATH | libc::O_TMPFILE)
                as u32,
            0,
            1,
        ),
        instruction(RETURN, DENY, 0, 0),
        instruction(RETURN, ALLOW, 0, 0),
        // The loader reads its own limits. Check both halves of new_limit.
        instruction(EQ, libc::SYS_prlimit64 as u32, 0, 8),
        instruction(LOAD, args, 0, 0),
        instruction(EQ, 0, 0, 4),
        instruction(LOAD, args + 2 * 8, 0, 0),
        instruction(EQ, 0, 0, 2),
        instruction(LOAD, args + 2 * 8 + 4, 0, 0),
        instruction(EQ, 0, 1, 0),
        instruction(RETURN, DENY, 0, 0),
        instruction(RETURN, ALLOW, 0, 0),
        // Only the anonymous copy can be sealed or queried for seals.
        // No leases, asynchronous signal recipients or locks.
        instruction(EQ, libc::SYS_fcntl as u32, 0, 9),
        instruction(LOAD, args + 8, 0, 0),
        instruction(EQ, libc::F_GETFD as u32, 6, 0),
        instruction(EQ, libc::F_GETFL as u32, 5, 0),
        instruction(EQ, libc::F_GET_SEALS as u32, 1, 0),
        instruction(EQ, libc::F_ADD_SEALS as u32, 0, 2),
        instruction(LOAD, args, 0, 0),
        instruction(EQ, snapshot_fd as u32, 1, 0),
        instruction(RETURN, DENY, 0, 0),
        instruction(RETURN, ALLOW, 0, 0),
    ];
    for number in [
        // The first exec starts the worker. Landlock only grants execute on
        // that file and its interpreter. Restrictions survive another exec.
        libc::SYS_execve,
        libc::SYS_exit,
        libc::SYS_exit_group,
        libc::SYS_read,
        libc::SYS_readv,
        libc::SYS_pread64,
        libc::SYS_lseek,
        libc::SYS_write,
        libc::SYS_writev,
        libc::SYS_close,
        libc::SYS_poll,
        libc::SYS_stat,
        libc::SYS_fstat,
        libc::SYS_newfstatat,
        libc::SYS_statx,
        libc::SYS_readlink,
        libc::SYS_readlinkat,
        libc::SYS_getcwd,
        libc::SYS_access,
        libc::SYS_faccessat,
        libc::SYS_faccessat2,
        libc::SYS_mmap,
        libc::SYS_mprotect,
        libc::SYS_munmap,
        libc::SYS_brk,
        libc::SYS_mremap,
        libc::SYS_madvise,
        libc::SYS_arch_prctl,
        libc::SYS_set_tid_address,
        libc::SYS_set_robust_list,
        libc::SYS_rseq,
        libc::SYS_futex,
        libc::SYS_sched_getaffinity,
        libc::SYS_sched_yield,
        libc::SYS_getcpu,
        libc::SYS_getrandom,
        libc::SYS_rt_sigaction,
        libc::SYS_rt_sigprocmask,
        libc::SYS_rt_sigreturn,
        libc::SYS_sigaltstack,
        libc::SYS_getpid,
        libc::SYS_gettid,
        libc::SYS_getuid,
        libc::SYS_geteuid,
        libc::SYS_getgid,
        libc::SYS_getegid,
        libc::SYS_clock_gettime,
        libc::SYS_clock_nanosleep,
        libc::SYS_nanosleep,
        libc::SYS_gettimeofday,
        libc::SYS_time,
        libc::SYS_getrusage,
    ] {
        rules.push(instruction(EQ, number as u32, 0, 1));
        rules.push(instruction(RETURN, ALLOW, 0, 0));
    }
    rules.push(instruction(RETURN, DENY, 0, 0));
    rules
}
