//! The parent enforces the policy, starts the worker and checks its reply.
//! Only `geox run` can publish the result. A preview has no destination.
//!
//! Input and output objects are pinned before the worker starts. A moved
//! directory keeps its pinned identity; a concurrent writer can still change
//! the input while the worker makes its sealed copy. The worker's operating
//! system restrictions do not confine the parent CLI.
#![expect(
    clippy::result_large_err,
    reason = "each error is made once and ends the run"
)]

use std::ffi::OsStr;
use std::fs;
use std::io::{Read, Write};
use std::num::NonZeroU64;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::process::{Child, ExitStatus};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Serialize, Serializer};
use serde_json::{json, Value};

use crate::diagnostics::{Code, Diagnostic, Location};
use crate::job::{
    Capability, Failure, Input, InputFormat, Job, OutputColumn, Provenance, Query, Reply,
    JOB_VERSION, MAX_SNAPSHOT_BYTES,
};
use crate::manifest::{
    resolve, resolve_output, Dataset, Format, GrantedPolicy, Manifest, OperatorGrant, PolicyTerms,
};
use crate::registry::WEB_MERCATOR_MAX_LATITUDE;
use crate::sql::Refusal;

mod encoding;
mod geojson;
mod geoparquet;
pub(crate) mod input_pin;
mod join;
pub use join::JoinInputs;
mod sandbox;

/// The memory that the engine of the worker may use. It is fixed in this
/// version and no manifest key changes it.
pub const MEMORY_LIMIT_BYTES: u64 = 1 << 30;

/// The most bytes that are read from the worker. `max_output_rows` does not
/// bound the size of a row, and the whole reply is held in memory.
pub const MAX_REPLY_BYTES: u64 = 64 << 20;

/// The encoded result has its own limit because property names repeat.
const MAX_FILE_BYTES: usize = 64 << 20;

/// Fixed operator ceilings for an interactive preview. A manifest can
/// narrow the file size, time and full result row limits.
pub const MAX_PREVIEW_ROWS: u64 = 1_000;
pub const MAX_PREVIEW_BYTES: u64 = 4 << 20;
pub const MAX_PREVIEW_INPUT_BYTES: u64 = 64 << 20;
pub const MAX_PREVIEW_MS: u64 = 30_000;

/// How often to look whether the worker has exited after its reply.
const EXIT_POLL: Duration = Duration::from_millis(2);

/// The longest wait for a reply before checking for cancellation again.
const CANCEL_POLL: Duration = Duration::from_millis(25);

fn canceled() -> Diagnostic {
    Diagnostic::error(Code::RunCanceled, "Execution was canceled.")
}

fn check_cancel(flag: &AtomicBool) -> Result<(), Diagnostic> {
    if flag.load(Ordering::Relaxed) {
        return Err(canceled());
    }
    Ok(())
}

fn pin_unsupported(error: &std::io::Error) -> bool {
    if error.kind() == std::io::ErrorKind::Unsupported {
        return true;
    }
    #[cfg(target_os = "linux")]
    {
        matches!(error.raw_os_error(), Some(libc::ENOSYS | libc::EINVAL))
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// What one run works on. The person who starts it is the operator and grants
/// the project directory and no network. The manifest can only narrow that.
pub struct Run<'a> {
    /// The canonical directory of the manifest.
    pub project: &'a Path,
    pub manifest: &'a Manifest,
    /// The dataset that the program reads.
    pub dataset: &'a Dataset,
    /// The source file, relative to `project` or absolute.
    pub source: &'a str,
    /// The place for the result, relative to `project` or absolute.
    pub output: &'a str,
    /// An absolute path. See [`find_worker`].
    pub worker: &'a Path,
}

/// Common execution inputs, without permission to publish anything.
pub struct Evaluation<'a> {
    pub project: &'a Path,
    pub manifest: &'a Manifest,
    pub dataset: &'a Dataset,
    pub worker: &'a Path,
}

/// The complete counts and bounded records of a successful preview.
#[derive(Debug)]
pub struct Preview {
    pub join_inputs: Option<JoinInputs>,
    pub counts: Counts,
    pub rows: Vec<Value>,
    pub limit: u64,
    pub policy: GrantedPolicy,
}

/// The optional spatial join can expand a processed left row into multiple pairs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub input: u64,
    /// Rows dropped by filters before the first join or aggregation.
    pub filtered: u64,
    /// Always 0, because an invalid row fails the run.
    pub invalid: u64,
    pub processed: u64,
    /// The same as `output` when the program has no aggregation.
    pub groups: u64,
    pub output: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub join: Option<crate::job::JoinCounts>,
}

/// Evidence for one completed publication. The policy is the intersection
/// applied by this run, which can be narrower than the project requested.
#[derive(Debug)]
pub struct Execution {
    pub join_inputs: Option<JoinInputs>,
    pub counts: Counts,
    pub provenance: Provenance,
    pub output_hash: String,
    pub output_bytes: u64,
    pub output_format: &'static str,
    pub policy: GrantedPolicy,
}

/// The diagnostic for a program that [`crate::sql::compile`] refuses.
pub fn refused(file: &str, refusal: &Refusal) -> Diagnostic {
    let names: Vec<&str> = refusal.unspecified.iter().map(|u| u.name()).collect();
    Diagnostic {
        span: Some(Location {
            file: file.to_owned(),
            span: refusal.span,
        }),
        actual: Some(json!({"unspecified": names})),
        hint: Some("spec/plan.md explains each open point.".into()),
        ..Diagnostic::error(
            Code::RunUnspecified,
            format!(
                "The language does not define the result here yet: {}.",
                names.join(", ")
            ),
        )
    }
}

/// The worker program: `configured`, which is the value of `GEOX_WORKER`, or
/// else `geox-worker` beside the running `executable`. A bare or relative name
/// is refused, because it would search `PATH` or the current directory, which
/// may hold files that came with the program.
pub fn find_worker(configured: Option<&OsStr>, executable: &Path) -> Result<PathBuf, Diagnostic> {
    let Some(configured) = configured else {
        let name = format!("geox-worker{}", std::env::consts::EXE_SUFFIX);
        return Ok(executable.with_file_name(name));
    };
    let path = PathBuf::from(configured);
    if path.is_absolute() {
        return Ok(path);
    }
    Err(Diagnostic::error(
        Code::RunUnavailable,
        "GEOX_WORKER must hold an absolute path.",
    ))
}

impl Run<'_> {
    /// Executes `query` and publishes to a fresh output name. Existing entries
    /// are rejected and remain unchanged.
    pub fn execute(&self, query: Query) -> Result<Counts, Diagnostic> {
        self.execute_report(query).map(|result| result.counts)
    }

    /// Like [`Run::execute`], with the evidence for the run manifest.
    pub fn execute_report(&self, query: Query) -> Result<Execution, Diagnostic> {
        self.execute_cancellable(query, &AtomicBool::new(false))
    }

    /// Set `cancel` to true to stop this execution. The last check is just
    /// before the rename. Use a separate flag for each independent job.
    pub fn execute_cancellable(
        &self,
        query: Query,
        cancel: &AtomicBool,
    ) -> Result<Execution, Diagnostic> {
        check_cancel(cancel)?;
        let evaluation = Evaluation {
            project: self.project,
            manifest: self.manifest,
            dataset: self.dataset,
            worker: self.worker,
        };
        let policy = evaluation.policy(false)?;
        let destination = self.destination(&policy)?;
        // The spelling itself must be new: a dangling symlink is occupied too.
        let requested = self.project.join(self.output);
        match requested.symlink_metadata() {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(self.unwritable("its filename is an existing symbolic link"));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(self.unwritable(&error.kind().to_string())),
        }
        let publication = crate::publish::FreshOutput::prepare(self.project, &destination)
            .map_err(|error| {
                if pin_unsupported(&error) {
                    unavailable("The operating system cannot pin the output safely.".into())
                } else {
                    self.unwritable(&error.kind().to_string())
                }
            })?;
        let extension = |name: &str| {
            requested
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case(name))
        };
        let parquet = extension("parquet") || extension("geoparquet");
        let point = if extension("geojson") {
            Some(geojson::geometry_column(&query.output).ok_or_else(|| {
                self.unwritable(
                    "GeoJSON requires exactly one OGC:CRS84 Point, Polygon or MultiPolygon",
                )
            })?)
        } else {
            None
        };
        if parquet && !geoparquet::supported(&query.output) {
            return Err(self.unwritable(
                "GeoParquet requires one supported geometry and only scalar attributes or H3 cells",
            ));
        }
        let result = evaluation.evaluate(query, &policy, None, cancel)?;
        let (contents, output_format) = if parquet {
            let bytes = geoparquet::encode(&result.columns, &result.rows, MAX_FILE_BYTES).map_err(
                |_| self.unwritable("invalid GeoParquet result or file larger than 64 MiB"),
            )?;
            (bytes, "geoparquet")
        } else {
            let format = if point.is_some() { "geojson" } else { "json" };
            let bytes = encoding::json(&result.columns, &result.rows, point, MAX_FILE_BYTES)
                .map_err(|error| match error.kind() {
                    std::io::ErrorKind::FileTooLarge => {
                        self.unwritable("the encoded file exceeds 64 MiB")
                    }
                    _ if point.is_some() => broken("sent an invalid GeoJSON feature"),
                    _ => broken("sent a result that is not JSON"),
                })?;
            (bytes, format)
        };
        let output_hash = crate::digest::bytes(&contents);

        // The run may have taken long enough for the directories to change.
        if self.destination(&policy)? != destination {
            return Err(self.unwritable("its path changed during the run"));
        }
        check_cancel(cancel)?;
        let published = publication
            .publish_if(&contents, || !cancel.load(Ordering::Relaxed))
            .map_err(|error| self.unwritable(&error.kind().to_string()))?;
        if !published {
            return Err(canceled());
        }
        Ok(Execution {
            join_inputs: result.join_inputs,
            counts: result.counts,
            provenance: result.provenance,
            output_hash,
            output_bytes: contents.len() as u64,
            output_format,
            policy,
        })
    }

    /// The output path with every link followed, also a link at its end, if the
    /// policy allows it and a file can be put there.
    fn destination(&self, policy: &GrantedPolicy) -> Result<PathBuf, Diagnostic> {
        // Where a link leads is not reported, because that would describe files
        // outside the project.
        let denied = |problem: &str, description: &str| Diagnostic {
            actual: Some(json!({"path": self.output, "problem": problem})),
            ..Diagnostic::error(
                Code::PolicyPath,
                format!("The output `{}` {description}.", self.shown_output()),
            )
        };
        let path = resolve(self.project, Path::new(self.output))
            .map_err(|_| denied("unresolvable", "cannot be resolved"))?;
        if !inside(&policy.terms().write_roots, &path)
            || !self.manifest.policy.write_root_matches(&path)
        {
            let problem = "does not lead into policy.write_roots";
            return Err(denied("outside_write_roots", problem));
        }
        // A dataset link can be redirected while the worker runs. Protect
        // both the target bound at manifest load and the current target.
        let datasets = self
            .manifest
            .datasets
            .iter()
            .flat_map(|dataset| [dataset.path.as_path(), dataset.declared_path.as_path()]);
        let project_files = [Path::new("geox.toml"), Path::new(self.source)];
        for file in datasets.chain(project_files) {
            let file = resolve(self.project, file)
                .map_err(|_| denied("unresolvable", "cannot be compared with the project files"))?;
            if same_file(&path, &file) {
                let problem = "is the source file, the manifest or a dataset";
                return Err(denied("project_file", problem));
            }
        }

        // Check the user's path before execution and again before staging.
        // A concurrent directory change after the check can still redirect a write.
        let destination = resolve_output(self.project, Path::new(self.output))
            .map_err(|_| self.unwritable("its path cannot be traversed"))?;
        if destination != path {
            return Err(self.unwritable("its path changed during resolution"));
        }
        if path.exists() && !path.is_file() {
            return Err(self.unwritable("it is not a regular file"));
        }
        if !path.parent().is_some_and(Path::is_dir) {
            return Err(self.unwritable("its directory does not exist"));
        }
        Ok(path)
    }

    fn unwritable(&self, reason: &str) -> Diagnostic {
        Diagnostic {
            hint: Some("An existing file is unchanged.".into()),
            ..Diagnostic::error(
                Code::RunOutput,
                format!(
                    "The output `{}` cannot be written: {reason}.",
                    self.shown_output()
                ),
            )
        }
    }

    /// Control characters are escaped, so that a message cannot drive a
    /// terminal.
    fn shown_output(&self) -> String {
        self.output.escape_debug().to_string()
    }
}

struct Validated {
    join_inputs: Option<JoinInputs>,
    rows: Vec<Vec<Value>>,
    columns: Vec<OutputColumn>,
    counts: Counts,
    provenance: Provenance,
}

impl Validated {
    fn records(&self) -> Vec<Record<'_>> {
        self.rows
            .iter()
            .map(|row| Record {
                columns: &self.columns,
                row,
            })
            .collect()
    }
}

impl Evaluation<'_> {
    /// Evaluate and validate all rows. Only the prefix is returned to the caller.
    pub fn preview(&self, query: Query, requested: NonZeroU64) -> Result<Preview, Diagnostic> {
        self.preview_cancellable(query, requested, &AtomicBool::new(false))
    }

    /// Like [`Evaluation::preview`] with a caller-owned cancellation flag.
    pub fn preview_cancellable(
        &self,
        query: Query,
        requested: NonZeroU64,
        cancel: &AtomicBool,
    ) -> Result<Preview, Diagnostic> {
        check_cancel(cancel)?;
        let policy = self.policy(true)?;
        let limit = requested
            .get()
            .min(MAX_PREVIEW_ROWS)
            .min(policy.terms().max_output_rows);
        let result = self.evaluate(query, &policy, Some(limit), cancel)?;
        // Column names repeat in the record representation, so even a small
        // worker reply can expand. Bound that representation before printing.
        let mut buffer = vec![0; MAX_PREVIEW_BYTES as usize];
        let mut remaining = buffer.as_mut_slice();
        serde_json::to_writer(&mut remaining, &result.records()).map_err(|_| Diagnostic {
            expected: Some(json!({"max_preview_bytes": MAX_PREVIEW_BYTES})),
            ..Diagnostic::error(
                Code::RunTimeout,
                "The preview records exceed the byte limit.",
            )
        })?;
        let used = MAX_PREVIEW_BYTES as usize - remaining.len();
        let rows = serde_json::from_slice(&buffer[..used])
            .map_err(|_| broken("sent a result that is not JSON"))?;
        check_cancel(cancel)?;
        Ok(Preview {
            join_inputs: result.join_inputs,
            counts: result.counts,
            rows,
            limit,
            policy,
        })
    }

    fn evaluate(
        &self,
        query: Query,
        policy: &GrantedPolicy,
        preview_limit: Option<u64>,
        cancel: &AtomicBool,
    ) -> Result<Validated, Diagnostic> {
        let limits = policy.terms();
        let (input, pinned_input) = self.input(policy)?;
        let mut job = Job {
            version: JOB_VERSION,
            zone_scan_for: None,
            input,
            query,
            max_input_bytes: limits.max_input_bytes,
            preview_limit,
            max_rows: limits.max_output_rows,
            memory_limit_bytes: MEMORY_LIMIT_BYTES,
        };
        let mut budget = WorkerBudget {
            started: Instant::now(),
            timeout: Duration::from_millis(limits.timeout_ms),
            reply_bytes: if preview_limit.is_some() {
                MAX_PREVIEW_BYTES
            } else {
                MAX_REPLY_BYTES
            },
        };
        if job.query.join.as_ref().is_some_and(|j| j.dataset.is_some()) {
            return self.evaluate_join(job, &pinned_input, policy, &mut budget, cancel);
        }
        let reply = call_worker(self.worker, &mut job, &pinned_input, &mut budget, cancel)?;
        check_cancel(cancel)?;
        self.accept(job, reply)
    }

    fn policy(&self, preview: bool) -> Result<GrantedPolicy, Diagnostic> {
        let grant = OperatorGrant::new(PolicyTerms {
            read_roots: vec![self.project.to_owned()],
            write_roots: if preview {
                Vec::new()
            } else {
                vec![self.project.to_owned()]
            },
            network: false,
            max_input_bytes: if preview {
                MAX_PREVIEW_INPUT_BYTES
            } else {
                MAX_SNAPSHOT_BYTES
            },
            max_output_rows: u64::MAX,
            timeout_ms: if preview { MAX_PREVIEW_MS } else { u64::MAX },
        });
        let grant = grant.map_err(|_| {
            Diagnostic::error(
                Code::PolicyPath,
                "The project directory cannot be resolved.",
            )
        })?;
        Ok(self.manifest.policy.intersect(&grant))
    }

    /// The dataset file with every link followed, if the policy allows it.
    fn input(&self, policy: &GrantedPolicy) -> Result<(Input, fs::File), Diagnostic> {
        let name = &self.dataset.name;
        let limits = policy.terms();
        let declared = &self.dataset.declared_path;
        let path = resolve(self.project, declared)
            .ok()
            .filter(|path| {
                *path == self.dataset.path
                    && inside(&limits.read_roots, path)
                    && self.manifest.policy.read_root_matches(path)
            })
            .ok_or_else(|| Diagnostic {
                actual: Some(json!({"dataset": name, "problem": "outside_read_roots"})),
                ..Diagnostic::error(
                    Code::PolicyPath,
                    format!("The dataset `{name}` does not lead into policy.read_roots."),
                )
            })?;
        let unreadable = |reason: &str| {
            Diagnostic::error(
                Code::RunFailed,
                format!("The dataset `{name}` cannot be read: {reason}."),
            )
        };
        // The static resolver accepts missing components. Require the kernel
        // to traverse the exact spelling before giving the worker a filename.
        let metadata = fs::metadata(declared).map_err(|e| unreadable(&e.kind().to_string()))?;
        if !metadata.is_file() {
            return Err(unreadable("it is not a regular file"));
        }
        if declared
            .canonicalize()
            .map_err(|e| unreadable(&e.kind().to_string()))?
            != path
        {
            return Err(unreadable("its path changed during resolution"));
        }
        let pinned = input_pin::open(self.project, &path, &metadata).map_err(|error| {
            if pin_unsupported(&error) {
                unavailable("The operating system cannot pin the input safely.".into())
            } else {
                unreadable(&error.kind().to_string())
            }
        })?;
        let (bytes, max) = (
            pinned
                .metadata()
                .map_err(|error| unreadable(&error.kind().to_string()))?
                .len(),
            limits.max_input_bytes,
        );
        if bytes > max {
            return Err(self.input_too_large(bytes, max));
        }
        let fd = pinned.as_raw_fd();
        Ok((
            Input {
                path: format!("/proc/self/fd/{fd}"),
                inherited_fd: Some(fd),
                snapshot_fd: None,
                format: match self.dataset.format {
                    Format::Csv => InputFormat::Csv,
                    Format::Parquet => InputFormat::Parquet,
                },
            },
            pinned,
        ))
    }

    fn input_too_large(&self, bytes: u64, max: u64) -> Diagnostic {
        let name = &self.dataset.name;
        Diagnostic {
            expected: Some(json!({"max_input_bytes": max})),
            actual: Some(json!({"dataset": name, "bytes": bytes})),
            ..Diagnostic::error(
                Code::PolicyInputSize,
                format!("The dataset `{name}` exceeds the effective max_input_bytes limit."),
            )
        }
    }

    fn accept(&self, job: Job, reply: Reply) -> Result<Validated, Diagnostic> {
        let (rows, output, input, processed, groups, join, provenance) = match reply {
            Reply::Done {
                provenance,
                rows,
                output_rows,
                input_rows,
                processed_rows,
                groups,
                join,
            } => (
                rows,
                output_rows,
                input_rows,
                processed_rows,
                groups,
                join,
                provenance,
            ),
            // The message can quote a value of the input, and a diagnostic must
            // not hold raw data.
            Reply::Failed { failure, .. } => return Err(self.failure(&job, failure)),
            Reply::Zones { .. } => return Err(broken("sent an unexpected zone reply")),
        };
        if output > job.max_rows || rows.len() as u64 > job.max_rows {
            return Err(self.failure(&job, Failure::RowLimit));
        }
        if provenance.input_bytes > job.max_input_bytes {
            return Err(self.input_too_large(provenance.input_bytes, job.max_input_bytes));
        }
        if !valid_provenance(&provenance) {
            return Err(broken("sent invalid run metadata"));
        }
        let columns = job.query.output;
        let expected_rows = job.preview_limit.map_or(output, |limit| output.min(limit));
        let consistent = rows.len() as u64 == expected_rows
            && groups.is_some() == job.query.groups_sql.is_some()
            && output <= groups.unwrap_or(output)
            && processed <= input
            && match (&job.query.join, join) {
                (None, None) => {
                    groups.unwrap_or(output) <= processed
                        && (groups.is_some() || output == processed)
                }
                (Some(query), Some(j)) => {
                    let zones = query.zones.len() as u64;
                    j.left == processed
                        && j.matched.checked_add(j.unmatched) == Some(j.left)
                        && j.multi_match <= j.matched
                        && j.pairs.checked_sub(j.matched).is_some_and(|extra| {
                            extra >= j.multi_match
                                && extra <= j.multi_match.saturating_mul(zones.saturating_sub(1))
                        })
                        && groups.unwrap_or(output) <= j.pairs
                        && (query.can_reduce_pairs || output == j.pairs)
                }
                _ => false,
            }
            && rows.iter().all(|row| row.len() == columns.len());
        if !consistent {
            return Err(broken("sent a result that does not add up"));
        }
        let counts = Counts {
            input,
            filtered: input - processed,
            invalid: 0,
            processed,
            groups: groups.unwrap_or(output),
            join,
            output,
        };
        Ok(Validated {
            join_inputs: None,
            rows,
            columns,
            counts,
            provenance,
        })
    }

    fn failure(&self, job: &Job, failure: Failure) -> Diagnostic {
        let name = &self.dataset.name;
        let (code, message, expected) = match failure {
            Failure::Unavailable(capability) => {
                let reason = match capability {
                    Capability::Geos => "Spatial joins and polygon inputs require the supported GEOS runtime.",
                    Capability::Area => "The worker could not verify the polygon area functions.",
                    Capability::Distance => "The worker could not verify the distance functions.",
                    Capability::DuckDb => "The worker requires a different version of DuckDB.",
                    Capability::H3 => {
                        "The worker could not verify the GeoX coordinate and H3 functions."
                    }
                    Capability::Csv => "The worker could not verify the DuckDB CSV reader.",
                    Capability::Parquet => "The worker could not verify the DuckDB Parquet reader.",
                };
                return Diagnostic {
                    actual: Some(json!({"unavailable": capability})),
                    ..unavailable(reason.into())
                };
            }
            Failure::InputSize { bytes } => {
                return self.input_too_large(bytes, job.max_input_bytes)
            }
            Failure::DuplicateHeader => (
                Code::SchemaDuplicateHeader,
                format!("The dataset `{name}` names a column twice."),
                None,
            ),
            Failure::Schema if job.zone_scan_for.is_some() => (
                Code::SchemaMismatch, format!("The dataset `{name}` must have label and coordinates columns."), None,
            ),
            Failure::Schema => {
                let columns = job.query.input_columns.iter();
                let columns: Vec<_> = columns
                    .map(|c| json!({"name": c.name, "type": c.ty}))
                    .collect();
                (
                    Code::SchemaMismatch,
                    format!(
                        "A declared column of the dataset `{name}` is missing or cannot be read \
                         as its declared type."
                    ),
                    Some(json!({"columns": columns})),
                )
            }
            Failure::WkbPolygon => (
                Code::DataCoordinateOutOfRange,
                format!("The dataset `{name}` requires valid, nonempty 2D WKB polygons within the declared CRS bounds. Geographic polygons must exclude the poles and span less than 180° longitude."),
                Some(json!({"encoding": "WKB", "max_vertices": crate::spatial::MAX_VERTICES})),
            ),
            Failure::WkbPoint => {
                use crate::job::ColumnType;
                use crate::registry::{WEB_MERCATOR_MAX_X, WEB_MERCATOR_MAX_Y};
                let columns: Vec<_> = job.query.input_columns.iter().filter_map(|column| {
                    let (x, y, units) = match column.ty {
                        ColumnType::Point => (180.0, 90.0, "degrees"),
                        ColumnType::WebMercator => (WEB_MERCATOR_MAX_X, WEB_MERCATOR_MAX_Y, "metres"),
                        _ => return None,
                    };
                    Some(json!({
                        "name": column.name, "type": column.ty, "units": units,
                        "x": {"min": -x, "max": x}, "y": {"min": -y, "max": y}
                    }))
                }).collect();
                (
                    Code::DataCoordinateOutOfRange,
                    format!("The dataset `{name}` requires 21-byte 2D WKB Points with finite coordinates within each column's declared CRS bounds."),
                    Some(json!({"encoding": "WKB", "bytes": 21, "columns": columns})),
                )
            }
            Failure::Coordinate => (
                Code::DataCoordinateOutOfRange,
                format!("The dataset `{name}` has a coordinate outside its allowed range."),
                Some(json!({"lon": {"min": -180, "max": 180}, "lat": {"min": -90, "max": 90}})),
            ),
            Failure::Area => (
                Code::RunFailed,
                "A ring or polygon area was nonpositive, nonfinite, or too sensitive to numerical precision.".into(),
                None,
            ),
            Failure::H3Polar => (
                Code::DataH3Polar,
                "H3 boundary and area at resolutions 3 through 15 require a cell centre within ±85° latitude.".into(),
                Some(json!({"max_unrestricted_resolution": 2, "max_absolute_centre_latitude": 85})),
            ),
            Failure::InvalidZone => (
                Code::RunFailed,
                "The spatial join requires valid, nonempty projected polygon zones.".into(),
                None,
            ),
            Failure::Projection => (
                Code::DataProjectionOutOfRange,
                format!("The dataset `{name}` has a latitude outside the Web Mercator map extent."),
                Some(
                    json!({"lat": {"min": -WEB_MERCATOR_MAX_LATITUDE, "max": WEB_MERCATOR_MAX_LATITUDE}}),
                ),
            ),
            Failure::RowLimit => (
                Code::RunRowLimit,
                "The result has more rows than policy.max_output_rows.".into(),
                Some(json!({"max_output_rows": job.max_rows})),
            ),
            Failure::Memory => (
                Code::RunTimeout,
                "The run exceeded its memory limit.".into(),
                Some(json!({"memory_limit_bytes": job.memory_limit_bytes})),
            ),
            Failure::Engine => (
                Code::RunFailed,
                format!("The engine failed while it read the dataset `{name}` or ran the program."),
                None,
            ),
        };
        Diagnostic {
            expected,
            ..Diagnostic::error(code, message)
        }
    }
}

fn valid_provenance(p: &Provenance) -> bool {
    let hash_ok = p.input_hash.strip_prefix("sha256:").is_some_and(|hex| {
        hex.len() == 64 && hex.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    });
    hash_ok
        && [&p.worker, &p.duckdb, &p.h3o].iter().all(|version| {
            (1..=128).contains(&version.len())
                && version
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
        })
}

fn inside(roots: &[PathBuf], path: &Path) -> bool {
    roots.iter().any(|root| path.starts_with(root))
}

/// True for equal resolved paths and for two names of one file, which differ
/// for a hard link or on a file system that ignores case.
fn same_file(a: &Path, b: &Path) -> bool {
    #[cfg(unix)]
    if let (Ok(a), Ok(b)) = (fs::metadata(a), fs::metadata(b)) {
        use std::os::unix::fs::MetadataExt;
        return (a.dev(), a.ino()) == (b.dev(), b.ino());
    }
    a == b
}

/// One row as an object with its fields in the order of the columns.
struct Record<'a> {
    columns: &'a [OutputColumn],
    row: &'a [Value],
}

impl Serialize for Record<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let names = self.columns.iter().map(|column| &column.name);
        serializer.collect_map(names.zip(self.row))
    }
}

struct WorkerBudget {
    started: Instant,
    timeout: Duration,
    reply_bytes: u64,
}

/// Runs one job and returns the reply. The worker has ended when this returns.
fn call_worker(
    worker: &Path,
    job: &mut Job,
    input: &fs::File,
    budget: &mut WorkerBudget,
    cancel: &AtomicBool,
) -> Result<Reply, Diagnostic> {
    check_cancel(cancel)?;
    if budget.started.elapsed() >= budget.timeout {
        return Err(Diagnostic::error(
            Code::RunTimeout,
            "Execution exceeded the effective timeout_ms limit.",
        ));
    }
    let (mut child, snapshot) = sandbox::spawn(
        worker,
        input,
        job.max_input_bytes,
        job.query.join.is_some() || job.query.input_columns.iter().any(|c| c.ty.is_polygon()),
    )
    .map_err(|error| {
        unavailable(format!(
            "The sandboxed worker cannot be started: {}.",
            error.kind()
        ))
    })?;
    job.input.snapshot_fd = Some(snapshot.as_raw_fd());
    // From the moment spawn succeeds, every early return must reap the child.
    let result = converse(&mut child, job, budget, cancel);
    if result.is_err() {
        // Both do nothing when it has already exited.
        let _ = child.kill();
        let _ = child.wait();
    }
    check_cancel(cancel)?;
    let bytes = result?;
    budget.reply_bytes -= bytes.len() as u64;
    serde_json::from_slice(&bytes).map_err(|_| broken("sent a reply that is not valid"))
}

/// Thread creation can fail under host resource limits. Propagate the error
/// so call_worker still kills and waits for the child, closing both pipes.
fn spawn_pipe_thread(role: &str, task: impl FnOnce() + Send + 'static) -> Result<(), Diagnostic> {
    thread::Builder::new()
        .spawn(task)
        .map(drop)
        .map_err(|error| {
            Diagnostic::error(
                Code::RunFailed,
                format!("Cannot start the worker {role} thread: {}.", error.kind()),
            )
        })
}

/// Exchanges the job for the bytes of the reply and waits for a clean exit.
fn converse(
    child: &mut Child,
    job: &Job,
    budget: &WorkerBudget,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, Diagnostic> {
    let started = budget.started;
    let timeout = budget.timeout;
    check_cancel(cancel)?;
    let serialized = serde_json::to_vec(job).map_err(|_| broken("cannot be given the job"))?;
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(broken("has no pipes"));
    };
    // Each pipe has its own thread so neither side waits on the other.
    // On timeout the parent kills the worker, closing the peer endpoints.
    spawn_pipe_thread("job writer", move || {
        // A worker that stops reading shows its reason in its reply or status.
        let _ = stdin.write_all(&serialized);
    })?;
    let max_reply = budget.reply_bytes;
    let (sender, receiver) = mpsc::channel();
    spawn_pipe_thread("reply reader", move || {
        let mut bytes = Vec::new();
        let read = stdout.take(max_reply + 1).read_to_end(&mut bytes);
        // The receiver is gone after a timeout.
        let _ = sender.send(read.map(|_| bytes));
    })?;

    let timed_out = || Diagnostic {
        expected: Some(json!({"timeout_ms": timeout.as_millis() as u64})),
        ..Diagnostic::error(
            Code::RunTimeout,
            "Execution exceeded the effective timeout_ms limit.",
        )
    };
    let bytes = loop {
        check_cancel(cancel)?;
        let remaining = timeout.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            return Err(timed_out());
        }
        match receiver.recv_timeout(remaining.min(CANCEL_POLL)) {
            Ok(Ok(bytes)) => break bytes,
            Err(RecvTimeoutError::Timeout) => continue,
            Ok(Err(_)) | Err(RecvTimeoutError::Disconnected) => {
                return Err(broken("sent a reply that cannot be read"));
            }
        }
    };
    if bytes.len() as u64 > max_reply {
        return Err(Diagnostic {
            expected: Some(json!({"max_reply_bytes": max_reply})),
            ..Diagnostic::error(
                Code::RunTimeout,
                "The result is too large to hold in memory.",
            )
        });
    }
    loop {
        check_cancel(cancel)?;
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(bytes),
            Ok(Some(status)) => return Err(crashed(status)),
            Ok(None) if started.elapsed() < timeout => thread::sleep(EXIT_POLL),
            Ok(None) => return Err(timed_out()),
            Err(_) => return Err(broken("cannot be waited for")),
        }
    }
}

/// The status that a program has when the system cannot load its libraries.
const LOADER_FAILED: i32 = 127;

fn crashed(status: ExitStatus) -> Diagnostic {
    if status.code() == Some(LOADER_FAILED) {
        return unavailable(
            "The worker program cannot load its libraries. The DuckDB library is probably \
             missing."
                .into(),
        );
    }
    Diagnostic {
        actual: Some(json!({"exit_status": status.code()})),
        // The text names the signal on Unix.
        ..broken(&format!("ended without a reply ({status})"))
    }
}

fn unavailable(message: String) -> Diagnostic {
    Diagnostic {
        hint: Some("The README explains how to set up DuckDB and build the worker.".into()),
        ..Diagnostic::error(Code::RunUnavailable, message)
    }
}

fn broken(problem: &str) -> Diagnostic {
    Diagnostic::error(Code::RunFailed, format!("The worker program {problem}."))
}
