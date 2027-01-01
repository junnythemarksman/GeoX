//! Process-local reuse for static whole-file checks. See spec/incremental.md.
//!
//! A session belongs to one compiler instance and one project. It never reads
//! a dataset, persists cache data, grants a capability or runs a worker.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::diagnostics::Diagnostic;
use crate::manifest::{load_with_bytes, Manifest};
use crate::semantics::{check, Program};
use crate::syntax::{ast, lexer::decode, parser::parse};

// Admission limits, not language limits. Large checks still run normally.
const MAX_FILES: usize = 8;
const MAX_FILE_NAME: usize = 512;
const MAX_BYTES: usize = 32 * 1024;
const MAX_RESOLVED_PATH_BYTES: usize = 256 * 1024;
const MAX_ERRORS: usize = 32;

/// Why a phase did or did not reuse a result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Hit,
    /// No previous result for this phase, including after eviction.
    Cold,
    SourceChanged,
    /// Includes changes to the resolved paths of an identical manifest.
    ManifestChanged,
    Disabled,
    TooLarge,
    /// Syntax or manifest diagnostics prevented binding.
    Skipped,
}

type Outcome<T> = Result<T, Arc<[Diagnostic]>>;

/// The complete static result and the work done to obtain it. A hit can
/// reproduce diagnostics. A successful check says nothing about run access.
pub struct Check {
    pub result: Outcome<Arc<Program>>,
    pub syntax: Status,
    pub types: Status,
}

/// Rechecks a set of editor buffers or static fixtures against one project.
/// Use a fresh session for a different project or trust boundary.
pub struct Session {
    manifest: PathBuf,
    enabled: bool,
    // Least recently checked first. Only the latest revision of a file stays.
    entries: VecDeque<Entry>,
}

struct Entry {
    file: String,
    source: Vec<u8>,
    syntax: Outcome<ast::Program>,
    typed: Option<Typed>,
}

struct Typed {
    manifest: Manifest,
    bytes: Vec<u8>,
    result: Outcome<Arc<Program>>,
}

// Even a short TOML array can repeat a long absolute project directory
// thousands of times after resolution. Count repeated paths separately.
fn resolved_path_bytes(manifest: &Manifest) -> usize {
    let policy = manifest.policy.terms();
    policy
        .read_roots
        .iter()
        .chain(&policy.write_roots)
        .chain(manifest.datasets.iter().map(|dataset| &dataset.path))
        .map(|path| path.as_os_str().len())
        .sum()
}

impl Session {
    /// Pass the path of geox.toml, preferably absolute for a long-lived caller.
    pub fn new(manifest: impl Into<PathBuf>) -> Self {
        Self {
            manifest: manifest.into(),
            enabled: true,
            entries: VecDeque::new(),
        }
    }

    /// Perform every phase afresh, retaining no entries.
    pub fn uncached(manifest: impl Into<PathBuf>) -> Self {
        Self {
            enabled: false,
            ..Self::new(manifest)
        }
    }

    /// Check these exact source bytes. The caller supplies the source snapshot.
    /// `file` is its diagnostic name, never a path opened by this function.
    pub fn check(&mut self, file: &str, source: &[u8]) -> Check {
        let previous = self
            .entries
            .iter()
            .position(|e| e.file == file)
            .and_then(|i| self.entries.remove(i));
        let status = if !self.enabled {
            Status::Disabled
        } else if file.len() > MAX_FILE_NAME || source.len() > MAX_BYTES {
            Status::TooLarge
        } else {
            match &previous {
                Some(entry) if entry.source == source => Status::Hit,
                Some(_) => Status::SourceChanged,
                None => Status::Cold,
            }
        };
        let store = !matches!(status, Status::Disabled | Status::TooLarge);
        let mut entry = match previous {
            Some(entry) if status == Status::Hit => entry,
            _ => Entry {
                file: file.to_owned(),
                source: if store { source.to_owned() } else { Vec::new() },
                syntax: decode(source, file)
                    .map_err(|error| vec![error])
                    .and_then(|text| parse(text, file))
                    .map_err(Arc::from),
                typed: None,
            },
        };
        let (result, types) = entry.check(&self.manifest, status);
        if store
            && result
                .as_ref()
                .err()
                .is_none_or(|errors| errors.len() <= MAX_ERRORS)
        {
            if self.entries.len() == MAX_FILES {
                self.entries.pop_front();
            }
            self.entries.push_back(entry);
        }
        Check {
            result,
            syntax: status,
            types,
        }
    }
}

impl Entry {
    fn check(&mut self, path: &Path, syntax: Status) -> (Outcome<Arc<Program>>, Status) {
        let tree = match &self.syntax {
            Ok(tree) => tree,
            Err(errors) => return (Err(errors.clone()), Status::Skipped),
        };
        // Validation depends on the current filesystem, even for identical
        // TOML. Never memoize a loader error or let it expose an old result.
        let (manifest, bytes) = match load_with_bytes(path) {
            Ok(loaded) => loaded,
            Err(errors) => {
                self.typed = None;
                return (Err(errors.into()), Status::Skipped);
            }
        };
        let types = match &self.typed {
            Some(old) if bytes == old.bytes && manifest == old.manifest => {
                return (old.result.clone(), Status::Hit);
            }
            _ if syntax == Status::Disabled => Status::Disabled,
            _ if syntax == Status::TooLarge
                || bytes.len() > MAX_BYTES
                || resolved_path_bytes(&manifest) > MAX_RESOLVED_PATH_BYTES =>
            {
                Status::TooLarge
            }
            Some(_) => Status::ManifestChanged,
            None if syntax == Status::Hit => Status::Cold,
            None => syntax,
        };
        let result = check(tree, &manifest, &self.file)
            .map(Arc::new)
            .map_err(Arc::from);
        self.typed = match types {
            Status::Disabled | Status::TooLarge => None,
            _ => Some(Typed {
                manifest,
                bytes,
                result: result.clone(),
            }),
        };
        (result, types)
    }
}
