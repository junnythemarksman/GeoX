//! Puts a complete file in its place in one step.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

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

    let mut attempt = 0_u32;
    loop {
        let name = format!(".geox-{}-{attempt}.tmp", std::process::id());
        let candidate = path.with_file_name(name);
        match options.open(&candidate) {
            // An earlier process with this ID left the file behind.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => attempt += 1,
            opened => return opened.map(|file| (candidate, file)),
        }
    }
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
