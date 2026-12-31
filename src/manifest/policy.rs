//! Policy as requested by a manifest, granted by an operator and in effect.
//! Also the path resolution that binds manifest paths to policy.
//!
//! Nothing here opens a file. Paths are resolved from directory entries and
//! symbolic links alone, so a path may name something that does not exist.
//! The answer holds only for the moment it was computed. Whoever opens a path
//! must resolve it again and compare it with the [`GrantedPolicy`].

use std::collections::VecDeque;
use std::ffi::OsString;
use std::io;
use std::path::{Component, Path, PathBuf};

/// The values that a request, a grant and a granted policy have in common. On
/// its own this type carries no authority.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PolicyTerms {
    pub read_roots: Vec<PathBuf>,
    pub write_roots: Vec<PathBuf>,
    pub network: bool,
    pub max_input_bytes: u64,
    pub max_output_rows: u64,
    pub timeout_ms: u64,
}

/// What a manifest asks for. It permits nothing, because whoever wrote the
/// program may also have written the manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestedPolicy(PolicyTerms);

impl RequestedPolicy {
    /// The roots of `terms` must come from [`resolve`].
    pub(super) fn new(terms: PolicyTerms) -> Self {
        Self(terms)
    }

    pub fn terms(&self) -> &PolicyTerms {
        &self.0
    }

    /// The part of this request that the operator grants. Every term of the
    /// result is at most the request and at most the grant.
    ///
    /// Takes O(r * g) time for r requested and g granted roots.
    pub fn intersect(&self, grant: &OperatorGrant) -> GrantedPolicy {
        let (request, grant) = (&self.0, &grant.0);
        GrantedPolicy(PolicyTerms {
            read_roots: intersect_roots(&request.read_roots, &grant.read_roots),
            write_roots: intersect_roots(&request.write_roots, &grant.write_roots),
            network: request.network && grant.network,
            max_input_bytes: request.max_input_bytes.min(grant.max_input_bytes),
            max_output_rows: request.max_output_rows.min(grant.max_output_rows),
            timeout_ms: request.timeout_ms.min(grant.timeout_ms),
        })
    }
}

/// The most that the operator allows. Build it only from trusted operator
/// configuration and never from a manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperatorGrant(PolicyTerms);

impl OperatorGrant {
    /// Resolves symbolic links in the roots, which need not exist. Fails when a
    /// root is relative or cannot be resolved.
    pub fn new(mut terms: PolicyTerms) -> io::Result<Self> {
        for root in terms.read_roots.iter_mut().chain(&mut terms.write_roots) {
            if !root.is_absolute() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "an operator root must be an absolute path",
                ));
            }
            *root = resolve(Path::new(""), root)?;
        }
        Ok(Self(terms))
    }
}

/// The policy in effect. [`RequestedPolicy::intersect`] is the only way to make
/// one, so code that enforces policy should take this type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrantedPolicy(PolicyTerms);

impl GrantedPolicy {
    pub fn terms(&self) -> &PolicyTerms {
        &self.0
    }
}

/// The deeper root of each pair where one contains the other, sorted and
/// without repeats.
fn intersect_roots(requested: &[PathBuf], granted: &[PathBuf]) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for request in requested {
        for grant in granted {
            if request.starts_with(grant) {
                roots.push(request.clone());
            } else if grant.starts_with(request) {
                roots.push(grant.clone());
            }
        }
    }
    roots.sort();
    roots.dedup();
    roots
}

/// Why a manifest path is rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PathProblem {
    Empty,
    Absolute,
    ParentComponent,
    /// A symbolic link leads out of the project.
    OutsideProject,
    OutsideReadRoots,
    /// The file system refused to answer, or the links form a loop.
    Unresolvable,
}

impl PathProblem {
    /// The stable name in the `actual` field, and a message.
    pub(super) fn describe(self) -> (&'static str, &'static str) {
        match self {
            Self::Empty => ("empty", "is empty"),
            Self::Absolute => ("absolute", "is absolute"),
            Self::ParentComponent => ("parent_component", "contains `..`"),
            Self::OutsideProject => (
                "outside_project",
                "leads out of the project through a symbolic link",
            ),
            Self::OutsideReadRoots => ("outside_read_roots", "is outside policy.read_roots"),
            Self::Unresolvable => ("unresolvable", "cannot be resolved"),
        }
    }
}

/// Resolves a path of the manifest inside `project`, which must be canonical.
/// The result is `project` or a path below it.
pub(super) fn resolve_in_project(project: &Path, declared: &str) -> Result<PathBuf, PathProblem> {
    if declared.is_empty() {
        return Err(PathProblem::Empty);
    }
    let declared = Path::new(declared);
    for component in declared.components() {
        match component {
            Component::Prefix(_) | Component::RootDir => return Err(PathProblem::Absolute),
            Component::ParentDir => return Err(PathProblem::ParentComponent),
            Component::CurDir | Component::Normal(_) => {}
        }
    }
    let resolved = resolve(project, declared).map_err(|_| PathProblem::Unresolvable)?;
    if resolved.starts_with(project) {
        Ok(resolved)
    } else {
        Err(PathProblem::OutsideProject)
    }
}

/// The number of symbolic links that Linux follows in one path.
const MAX_LINKS: usize = 40;

/// Follows every symbolic link in `path`, starting from the canonical `base`.
///
/// Unlike [`std::fs::canonicalize`] this accepts components that do not exist.
/// It also follows a link whose target is missing, because such a link could
/// otherwise pass for a missing file inside `base`. Any other failure to read
/// a component is an error, so an unreadable directory never passes.
///
/// Makes at most one or two file system calls for each component, and links
/// add at most [`MAX_LINKS`] targets.
pub(crate) fn resolve(base: &Path, path: &Path) -> io::Result<PathBuf> {
    let mut resolved = base.to_owned();
    let mut pending: VecDeque<OsString> = components(path);
    let mut links = 0;
    while let Some(component) = pending.pop_front() {
        if component == "." {
            continue;
        }
        if component == ".." {
            // `resolved` holds no links, so its parent is the real one.
            resolved.pop();
            continue;
        }
        // Pushing a root replaces the whole path.
        let candidate = resolved.join(component);
        match candidate.symlink_metadata() {
            Ok(metadata) if metadata.is_symlink() => {
                links += 1;
                if links > MAX_LINKS {
                    return Err(io::Error::other("too many symbolic links"));
                }
                for target in components(&candidate.read_link()?).into_iter().rev() {
                    pending.push_front(target);
                }
            }
            Ok(_) => resolved = candidate,
            Err(error) if error.kind() == io::ErrorKind::NotFound => resolved = candidate,
            Err(error) => return Err(error),
        }
    }
    Ok(resolved)
}

fn components(path: &Path) -> VecDeque<OsString> {
    path.components()
        .map(|component| component.as_os_str().to_owned())
        .collect()
}
