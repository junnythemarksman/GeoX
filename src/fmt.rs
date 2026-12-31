//! `geox fmt`: formats one source file in place.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use geox::diagnostics::{Code, Diagnostic, Location, Span};
use geox::syntax::format::format;
use geox::syntax::lexer::decode;
use serde_json::json;

use crate::cli::Success;

/// Formats `file`, or with `check` only compares it to its canonical layout.
/// Any error leaves the file unchanged.
pub fn run(file: &str, check: bool) -> Result<Success, Vec<Diagnostic>> {
    let (path, bytes) = read_source(file)?;
    let source = decode(&bytes, file).map_err(|error| vec![error])?;
    let formatted = format(source, file)?;
    let changed = formatted != source;

    if changed && check {
        return Err(vec![Diagnostic {
            span: Some(Location {
                file: file.to_owned(),
                span: Span::new(0, source.len()),
            }),
            hint: Some("Run `geox fmt` on the file.".into()),
            ..Diagnostic::error(
                Code::FmtNotCanonical,
                "The file is not in the canonical layout.",
            )
        }]);
    }
    if changed {
        replace(&path, formatted.as_bytes()).map_err(|error| {
            let message = format!("Cannot replace `{file}`: {error}.");
            vec![Diagnostic {
                hint: Some("The file is unchanged.".into()),
                ..Diagnostic::error(Code::CliUnwritableSource, message)
            }]
        })?;
    }
    let outcome = if changed { "is now" } else { "was already" };
    Ok(Success {
        text: format!("`{file}` {outcome} in the canonical layout."),
        field: ("fmt", json!({ "file": file, "changed": changed })),
    })
}

/// The resolved path and the bytes of a source file. Resolving symbolic links
/// first means that `fmt` replaces the file and a link keeps pointing to it.
pub fn read_source(file: &str) -> Result<(PathBuf, Vec<u8>), Vec<Diagnostic>> {
    fs::canonicalize(file)
        .and_then(|path| read_regular_file(&path).map(|bytes| (path, bytes)))
        .map_err(|error| {
            let message = format!("Cannot read `{file}`: {error}.");
            vec![Diagnostic::error(Code::CliUnreadableSource, message)]
        })
}

/// Refuses devices and pipes, which could block or never end.
fn read_regular_file(path: &Path) -> io::Result<Vec<u8>> {
    if !fs::metadata(path)?.is_file() {
        return Err(io::Error::other("it is not a regular file"));
    }
    fs::read(path)
}

/// Replaces the regular file at `path` in one step, so a reader or a crash sees
/// either the old or the new contents. Keeps the owner and the permissions.
fn replace(path: &Path, contents: &[u8]) -> io::Result<()> {
    // A rename needs no write permission on the file itself, so ask for it.
    let original = OpenOptions::new().write(true).open(path)?;
    let (temporary_path, temporary) = create_beside(path)?;
    let result =
        fill(temporary, contents, &original).and_then(|()| fs::rename(&temporary_path, path));
    if result.is_err() {
        // The first error matters more than a leftover file.
        let _ = fs::remove_file(&temporary_path);
    }
    result
}

/// Creates a new file in the directory of `path`, since a rename is atomic only
/// within one file system. Only the owner can open it.
fn create_beside(path: &Path) -> io::Result<(PathBuf, File)> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);

    let mut attempt = 0_u32;
    loop {
        let name = format!(".geox-fmt-{}-{attempt}.tmp", std::process::id());
        let candidate = path.with_file_name(name);
        match options.open(&candidate) {
            // An earlier process with this ID left the file behind.
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => attempt += 1,
            opened => return opened.map(|file| (candidate, file)),
        }
    }
}

/// Writes `contents` to disk and copies the owner and permissions of `original`.
fn fill(mut file: File, contents: &[u8], original: &File) -> io::Result<()> {
    let metadata = original.metadata()?;
    file.write_all(contents)?;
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
    file.sync_all()
}
