//! The parent side of `geox run`: it enforces the policy, starts the worker,
//! checks its reply and publishes the result.
//!
//! Paths are checked again right before they are used, but a check and the use
//! after it are two steps. Another process that changes links or directories
//! between them can still redirect a read or a write. Only isolation by the
//! operating system closes that gap.
#![expect(
    clippy::result_large_err,
    reason = "each error is made once and ends the run"
)]

use std::ffi::OsStr;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Serialize, Serializer};
use serde_json::{json, Value};

use crate::diagnostics::{Code, Diagnostic, Location};
use crate::job::{
    Capability, Failure, Input, InputFormat, Job, OutputColumn, Provenance, Query, Reply,
    JOB_VERSION,
};
use crate::manifest::{
    resolve, Dataset, Format, GrantedPolicy, Manifest, OperatorGrant, PolicyTerms,
};
use crate::sql::Refusal;

/// The memory that the engine of the worker may use. It is fixed in this
/// version and no manifest key changes it.
pub const MEMORY_LIMIT_BYTES: u64 = 1 << 30;

/// The most bytes that are read from the worker. `max_output_rows` does not
/// bound the size of a row, and the whole reply is held in memory.
pub const MAX_REPLY_BYTES: u64 = 64 << 20;

/// How often to look whether the worker has exited after its reply.
const EXIT_POLL: Duration = Duration::from_millis(2);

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

/// Rows at each stage, with `output <= groups <= processed <= input`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub input: u64,
    /// The input rows that a filter before the first aggregation dropped.
    pub filtered: u64,
    /// Always 0, because an invalid row fails the run.
    pub invalid: u64,
    pub processed: u64,
    /// The same as `output` when the program has no aggregation.
    pub groups: u64,
    pub output: u64,
}

/// Evidence for one completed publication. The policy is the intersection
/// applied by this run, which can be narrower than the project requested.
#[derive(Debug)]
pub struct Execution {
    pub counts: Counts,
    pub provenance: Provenance,
    pub output_hash: String,
    pub output_bytes: u64,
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
    /// Executes `query` and publishes its result. After any error an existing
    /// output file is unchanged.
    pub fn execute(&self, query: Query) -> Result<Counts, Diagnostic> {
        self.execute_report(query).map(|result| result.counts)
    }

    /// Like [`Run::execute`], with the evidence for the run manifest.
    pub fn execute_report(&self, query: Query) -> Result<Execution, Diagnostic> {
        let policy = self.policy()?;
        let limits = policy.terms();
        let destination = self.destination(&policy)?;
        let job = Job {
            version: JOB_VERSION,
            input: self.input(&policy)?,
            query,
            max_input_bytes: limits.max_input_bytes,
            max_rows: limits.max_output_rows,
            memory_limit_bytes: MEMORY_LIMIT_BYTES,
        };
        let timeout = Duration::from_millis(limits.timeout_ms);
        let reply = call_worker(self.worker, &job, timeout)?;
        let (contents, counts, provenance) = self.accept(&job, reply)?;
        let output_hash = crate::digest::bytes(&contents);

        // The run may have taken long enough for the directories to change.
        if self.destination(&policy)? != destination {
            return Err(self.unwritable("its path changed during the run"));
        }
        crate::publish::publish(&destination, &contents)
            .map_err(|error| self.unwritable(&error.kind().to_string()))?;
        Ok(Execution {
            counts,
            provenance,
            output_hash,
            output_bytes: contents.len() as u64,
            policy,
        })
    }

    fn policy(&self) -> Result<GrantedPolicy, Diagnostic> {
        let grant = OperatorGrant::new(PolicyTerms {
            read_roots: vec![self.project.to_owned()],
            write_roots: vec![self.project.to_owned()],
            network: false,
            max_input_bytes: u64::MAX,
            max_output_rows: u64::MAX,
            timeout_ms: u64::MAX,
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
    fn input(&self, policy: &GrantedPolicy) -> Result<Input, Diagnostic> {
        let name = &self.dataset.name;
        let limits = policy.terms();
        let path = resolve(self.project, &self.dataset.path)
            .ok()
            .filter(|path| inside(&limits.read_roots, path))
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
        let metadata = fs::metadata(&path).map_err(|e| unreadable(&e.kind().to_string()))?;
        if !metadata.is_file() {
            return Err(unreadable("it is not a regular file"));
        }
        let (bytes, max) = (metadata.len(), limits.max_input_bytes);
        if bytes > max {
            return Err(self.input_too_large(bytes, max));
        }
        Ok(Input {
            path: path
                .into_os_string()
                .into_string()
                .map_err(|_| unreadable("its path is not valid UTF-8"))?,
            format: match self.dataset.format {
                Format::Csv => InputFormat::Csv,
                Format::Parquet => InputFormat::Parquet,
            },
        })
    }

    fn input_too_large(&self, bytes: u64, max: u64) -> Diagnostic {
        let name = &self.dataset.name;
        Diagnostic {
            expected: Some(json!({"max_input_bytes": max})),
            actual: Some(json!({"dataset": name, "bytes": bytes})),
            ..Diagnostic::error(
                Code::PolicyInputSize,
                format!("The dataset `{name}` is larger than policy.max_input_bytes."),
            )
        }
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
        if !inside(&policy.terms().write_roots, &path) {
            let problem = "does not lead into policy.write_roots";
            return Err(denied("outside_write_roots", problem));
        }
        let datasets = self.manifest.datasets.iter().map(|d| d.path.as_path());
        let project_files = [Path::new("geox.toml"), Path::new(self.source)];
        for file in datasets.chain(project_files) {
            let file = resolve(self.project, file)
                .map_err(|_| denied("unresolvable", "cannot be compared with the project files"))?;
            if same_file(&path, &file) {
                let problem = "is the source file, the manifest or a dataset";
                return Err(denied("project_file", problem));
            }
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

    /// The file contents and the counts of a reply that fits the job.
    fn accept(&self, job: &Job, reply: Reply) -> Result<(Vec<u8>, Counts, Provenance), Diagnostic> {
        let (rows, input, processed, groups, provenance) = match reply {
            Reply::Done {
                provenance,
                rows,
                input_rows,
                processed_rows,
                groups,
            } => (rows, input_rows, processed_rows, groups, provenance),
            // The message can quote a value of the input, and a diagnostic must
            // not hold raw data.
            Reply::Failed { failure, .. } => return Err(self.failure(job, failure)),
        };
        let output = rows.len() as u64;
        if output > job.max_rows {
            return Err(self.failure(job, Failure::RowLimit));
        }
        if provenance.input_bytes > job.max_input_bytes {
            return Err(self.input_too_large(provenance.input_bytes, job.max_input_bytes));
        }
        if !valid_provenance(&provenance) {
            return Err(broken("sent invalid run metadata"));
        }
        let columns = &job.query.output;
        let consistent = groups.is_some() == job.query.groups_sql.is_some()
            && output <= groups.unwrap_or(output)
            && groups.unwrap_or(output) <= processed
            && processed <= input
            // Without an aggregation nothing but a filter drops a row.
            && (groups.is_some() || output == processed)
            && rows.iter().all(|row| row.len() == columns.len());
        if !consistent {
            return Err(broken("sent a result that does not add up"));
        }
        let records: Vec<Record> = rows.iter().map(|row| Record { columns, row }).collect();
        let mut contents =
            serde_json::to_vec(&records).map_err(|_| broken("sent a result that is not JSON"))?;
        contents.push(b'\n');
        let counts = Counts {
            input,
            filtered: input - processed,
            invalid: 0,
            processed,
            groups: groups.unwrap_or(output),
            output,
        };
        Ok((contents, counts, provenance))
    }

    fn failure(&self, job: &Job, failure: Failure) -> Diagnostic {
        let name = &self.dataset.name;
        let (code, message, expected) = match failure {
            Failure::Unavailable(capability) => {
                let reason = match capability {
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
            Failure::Coordinate => (
                Code::DataCoordinateOutOfRange,
                format!("The dataset `{name}` has a coordinate outside its allowed range."),
                Some(json!({"lon": {"min": -180, "max": 180}, "lat": {"min": -90, "max": 90}})),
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

/// Runs one job and returns the reply. The worker has ended when this returns.
fn call_worker(worker: &Path, job: &Job, timeout: Duration) -> Result<Reply, Diagnostic> {
    let started = Instant::now();
    let mut child = Command::new(worker)
        // Nothing in the project directory can then be found by a relative
        // name.
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        // It could quote raw data, and an unread pipe could block the worker.
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| {
            unavailable(format!(
                "The worker program cannot be started: {}.",
                error.kind()
            ))
        })?;
    let result = converse(&mut child, job, started, timeout);
    if result.is_err() {
        // Both do nothing when it has already exited.
        let _ = child.kill();
        let _ = child.wait();
    }
    let bytes = result?;
    serde_json::from_slice(&bytes).map_err(|_| broken("sent a reply that is not valid"))
}

/// Exchanges the job for the bytes of the reply and waits for a clean exit.
fn converse(
    child: &mut Child,
    job: &Job,
    started: Instant,
    timeout: Duration,
) -> Result<Vec<u8>, Diagnostic> {
    let job = serde_json::to_vec(job).map_err(|_| broken("cannot be given the job"))?;
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(broken("has no pipes"));
    };
    // Each pipe has its own thread, so neither side can wait for the other. No
    // thread is joined, because a process that the worker started could keep a
    // pipe open past the timeout.
    thread::spawn(move || {
        // A worker that stops reading shows its reason in its reply or status.
        let _ = stdin.write_all(&job);
    });
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut bytes = Vec::new();
        let read = stdout.take(MAX_REPLY_BYTES + 1).read_to_end(&mut bytes);
        // The receiver is gone after a timeout.
        let _ = sender.send(read.map(|_| bytes));
    });

    let timed_out = || Diagnostic {
        expected: Some(json!({"timeout_ms": timeout.as_millis() as u64})),
        ..Diagnostic::error(Code::RunTimeout, "The run exceeded policy.timeout_ms.")
    };
    let bytes = match receiver.recv_timeout(timeout.saturating_sub(started.elapsed())) {
        Ok(Ok(bytes)) => bytes,
        Err(RecvTimeoutError::Timeout) => return Err(timed_out()),
        Ok(Err(_)) | Err(RecvTimeoutError::Disconnected) => {
            return Err(broken("sent a reply that cannot be read"));
        }
    };
    if bytes.len() as u64 > MAX_REPLY_BYTES {
        return Err(Diagnostic {
            expected: Some(json!({"max_reply_bytes": MAX_REPLY_BYTES})),
            ..Diagnostic::error(
                Code::RunTimeout,
                "The result is too large to hold in memory.",
            )
        });
    }
    loop {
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
