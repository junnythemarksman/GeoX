//! Puts a complete file in its place in one step.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

// Runs only create new files. The formatter still replaces an existing file.
#[cfg(target_os = "linux")]
mod fresh;
#[cfg(target_os = "linux")]
pub(crate) use fresh::FreshOutput;

#[cfg(not(target_os = "linux"))]
pub(crate) struct FreshOutput;

#[cfg(not(target_os = "linux"))]
impl FreshOutput {
    pub(crate) fn prepare(_: &Path, _: &Path) -> io::Result<Self> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub(crate) fn publish_if(self, _: &[u8], _: impl FnOnce() -> bool) -> io::Result<bool> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// Writes `contents` to a temporary file beside `path` and renames it, so a
/// reader or a crash sees either the old or the new contents. An error leaves
/// an existing file unchanged. A replaced file keeps its owner and permissions.
///
/// `path` must be resolved and must not name a device or a pipe.
pub fn publish(path: &Path, contents: &[u8]) -> io::Result<()> {
    publish_if(path, contents, || true).map(|_| ())
}

/// Check for cancellation after staging and before committing to the rename.
/// Returns false when the caller declines publication.
pub(crate) fn publish_if(
    path: &Path,
    contents: &[u8],
    proceed: impl FnOnce() -> bool,
) -> io::Result<bool> {
    // A rename needs no write permission on the file itself, so ask for it.
    let original = match OpenOptions::new().write(true).open(path) {
        Ok(file) => Some(file),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let (temporary_path, temporary) = create_beside(path, original.is_some())?;
    let result = fill(temporary, contents, original.as_ref()).and_then(|()| {
        if !proceed() {
            return Ok(false);
        }
        fs::rename(&temporary_path, path)?;
        Ok(true)
    });
    if !matches!(result, Ok(true)) {
        // The first error matters more than a leftover file.
        let _ = fs::remove_file(&temporary_path);
    }
    result
}

/// Creates a new file in the directory of `path`, since a rename is atomic only
/// within one file system. With `private` only the owner can open it, because
/// the permissions of the original are not in place yet.
fn create_beside(path: &Path, private: bool) -> io::Result<(PathBuf, File)> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if private {
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    }

    for attempt in 0..=u32::MAX {
        let name = format!(".geox-{}-{attempt}.tmp", std::process::id());
        // If the resolved destination is new, create_new would allow staging
        // directly under its name. Skip case variants on every filesystem.
        if path
            .file_name()
            .is_some_and(|file| file.eq_ignore_ascii_case(std::ffi::OsStr::new(&name)))
        {
            continue;
        }
        let candidate = path.with_file_name(name);
        match options.open(&candidate) {
            // An earlier process with this ID left the file behind.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            opened => return opened.map(|file| (candidate, file)),
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Writes `contents` to disk and copies the owner and permissions of `original`.
fn fill(mut file: File, contents: &[u8], original: Option<&File>) -> io::Result<()> {
    file.write_all(contents)?;
    if let Some(original) = original {
        let metadata = original.metadata()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::{fchown, MetadataExt};
            let created = file.metadata()?;
            if (created.uid(), created.gid()) != (metadata.uid(), metadata.gid()) {
                fchown(&file, Some(metadata.uid()), Some(metadata.gid()))?;
            }
        }
        // This comes after the change of owner, which may clear some mode bits.
        file.set_permissions(metadata.permissions())?;
    }
    file.sync_all()
}

#[test]
fn cancellation_after_staging_discards_the_temporary_file() {
    let folder = std::env::temp_dir().join(format!("geox-staged-{}", std::process::id()));
    fs::create_dir(&folder).unwrap();
    let path = folder.join("result.json");
    fs::write(&path, "prior").unwrap();
    let published = publish_if(&path, b"new", || {
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
        false
    })
    .unwrap();
    assert!(!published);
    assert_eq!(fs::read_to_string(&path).unwrap(), "prior");
    fs::remove_file(path).unwrap();
    fs::remove_dir(folder).unwrap();
}

#[test]
fn a_new_destination_is_invisible_until_rename_even_with_a_staging_name() {
    let id = std::process::id();
    let folder = std::env::temp_dir().join(format!("geox-staging-name-{id}"));
    fs::create_dir(&folder).unwrap();
    for (attempt, name) in [
        (0, format!(".geox-{id}-0.tmp")),
        (1, format!(".GEOX-{id}-1.TMP")),
    ] {
        // The first published file occupies attempt zero on the second pass.
        let path = folder.join(name);
        let lowercase = folder.join(format!(".geox-{id}-{attempt}.tmp"));
        for commit in [false, true] {
            let published = publish_if(&path, b"contents", || {
                assert!(!path.exists());
                assert!(!lowercase.exists());
                commit
            })
            .unwrap();
            assert_eq!(published, commit);
            assert_eq!(path.exists(), commit);
            assert_eq!(
                fs::read_dir(&folder).unwrap().count(),
                attempt + usize::from(commit)
            );
        }
        assert_eq!(fs::read(path).unwrap(), b"contents");
    }
    fs::remove_dir_all(folder).unwrap();
}
