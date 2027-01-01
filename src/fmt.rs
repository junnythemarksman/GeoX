//! `geox fmt`: formats one source file in place.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use geox::diagnostics::{Code, Diagnostic, Location, Span};
use geox::publish::publish;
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
        publish(&path, formatted.as_bytes()).map_err(|error| {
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
        fields: vec![("fmt", json!({ "file": file, "changed": changed }))],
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
