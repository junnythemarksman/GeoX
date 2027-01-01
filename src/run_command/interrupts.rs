//! Linux CLI only. The library never takes over a caller's signal handlers.

use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

static LISTENER: Mutex<()> = Mutex::new(());
static CANCEL: AtomicBool = AtomicBool::new(false);

extern "C" fn interrupt(_: libc::c_int) {
    // No locks, allocation, logging or worker operations in the handler.
    CANCEL.store(true, Ordering::Relaxed);
}

pub(super) struct Listener {
    _exclusive: MutexGuard<'static, ()>,
    saved: Vec<(libc::c_int, libc::sigaction)>,
}

impl Listener {
    pub(super) fn flag(&self) -> &AtomicBool {
        &CANCEL
    }
}

pub(super) fn listen() -> io::Result<Listener> {
    let mut listener = Listener {
        _exclusive: LISTENER.try_lock().map_err(|_| io::ErrorKind::WouldBlock)?,
        saved: Vec::with_capacity(3),
    };
    CANCEL.store(false, Ordering::Relaxed);
    // SAFETY: zero initializes the Linux action fields, including the empty
    // signal mask. The handler takes one signal number and lives forever.
    let mut action: libc::sigaction = unsafe { std::mem::zeroed() };
    action.sa_flags = libc::SA_RESTART;
    for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGXFSZ] {
        // An inherited file size limit can stop snapshot or output staging.
        // Let write return EFBIG so both programs can report the failure.
        // SIG_IGN survives exec of the worker. The limit itself is unchanged.
        action.sa_sigaction = if signal == libc::SIGXFSZ {
            libc::SIG_IGN
        } else {
            interrupt as *const () as libc::sighandler_t
        };
        let mut previous = std::mem::MaybeUninit::uninit();
        // SAFETY: both structures are live for the call. On success sigaction
        // initializes previous. Drop also rolls back a partial installation.
        unsafe {
            if libc::sigaction(signal, &action, previous.as_mut_ptr()) != 0 {
                return Err(io::Error::last_os_error());
            }
            listener.saved.push((signal, previous.assume_init()));
        }
    }
    Ok(listener)
}

impl Drop for Listener {
    fn drop(&mut self) {
        for (signal, action) in self.saved.iter().rev() {
            // SAFETY: restore exactly the saved action for this signal.
            if unsafe { libc::sigaction(*signal, action, std::ptr::null_mut()) } != 0 {
                // Try every restoration. A completed publication stands.
                let error = io::Error::last_os_error();
                let _ = writeln!(io::stderr(), "Cannot restore signal {signal}: {error}");
            }
        }
    }
}

#[test]
fn cancellation_restores_signal_handlers() {
    // Never replace the test runner's own signal handlers.
    const CHILD: &str = "GEOX_TEST_SIGNAL_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .arg("cancellation_restores_signal_handlers")
            .env(CHILD, "1")
            .status()
            .unwrap();
        assert!(status.success());
        return;
    }
    for signal in [libc::SIGINT, libc::SIGTERM] {
        // SAFETY: use the standard ignore disposition in the isolated child.
        assert_ne!(
            unsafe { libc::signal(signal, libc::SIG_IGN) },
            libc::SIG_ERR
        );
    }
    // SAFETY: the subprocess starts each iteration with the default action
    // for SIGXFSZ so we can verify that the listener restores it.
    assert_ne!(
        unsafe { libc::signal(libc::SIGXFSZ, libc::SIG_DFL) },
        libc::SIG_ERR
    );
    for signal in [libc::SIGINT, libc::SIGTERM] {
        let listener = listen().unwrap();
        assert!(listen().is_err());
        // SAFETY: the listener ignores SIGXFSZ in this isolated child.
        assert_eq!(unsafe { libc::raise(libc::SIGXFSZ) }, 0);
        assert!(!listener.flag().load(Ordering::Relaxed));
        for _ in 0..2 {
            // SAFETY: raise targets the current thread in this child only.
            assert_eq!(unsafe { libc::raise(signal) }, 0);
            assert!(listener.flag().load(Ordering::Relaxed));
        }
        drop(listener);
        // SAFETY: inspect the restored disposition in the child.
        assert_eq!(
            unsafe { libc::signal(libc::SIGXFSZ, libc::SIG_DFL) },
            libc::SIG_DFL
        );
        for saved in [libc::SIGINT, libc::SIGTERM] {
            // SAFETY: reinstall the initial disposition and inspect the old one.
            assert_eq!(unsafe { libc::signal(saved, libc::SIG_IGN) }, libc::SIG_IGN);
        }
    }
}
