//! The only worker launcher. Prepare the file policy and syscall filter in
//! the parent. Apply both before executing even a user-configured worker.

#[cfg(all(
    target_os = "linux",
    target_arch = "x86_64",
    target_pointer_width = "64"
))]
mod linux;
#[cfg(all(
    target_os = "linux",
    target_arch = "x86_64",
    target_pointer_width = "64"
))]
pub(super) use linux::spawn;

#[cfg(not(all(
    target_os = "linux",
    target_arch = "x86_64",
    target_pointer_width = "64"
)))]
pub(super) fn spawn(
    _: &std::path::Path,
    _: &std::fs::File,
    _: u64,
    _: bool,
) -> std::io::Result<(std::process::Child, std::fs::File)> {
    Err(std::io::ErrorKind::Unsupported.into())
}
