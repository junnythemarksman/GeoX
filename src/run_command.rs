//! Execute one source file with `geox run` or `geox preview`.

#[cfg(target_os = "linux")]
mod interrupts;

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::num::NonZeroU64;
use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use geox::diagnostics::{Code, Diagnostic};
use geox::ir::{lower, Effect, Operation};
use geox::job::JOB_VERSION;
use geox::run::{
    find_worker, refused, Evaluation, Preview, Run, MAX_PREVIEW_BYTES, MAX_REPLY_BYTES,
    MEMORY_LIMIT_BYTES,
};
use geox::sql::compile;
use serde_json::json;

use crate::check;
use crate::cli::Success;

/// Version of the `run` field, specified in spec/run.md.
const RUN_VERSION: u32 = 4;

pub enum Action<'a> {
    Run(&'a str),
    Preview(NonZeroU64),
}

/// Both commands go through the same static checks and SQL compiler.
pub fn execute(file: &str, action: Action<'_>) -> Result<Success, Vec<Diagnostic>> {
    let started = Instant::now();
    let started_unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|duration| duration.as_millis());
    let (program, manifest, source) = check::load_source(file)?;
    let ir = lower(&program, &manifest, file)?;
    let query = compile(&ir).map_err(|refusal| vec![refused(file, &refusal)])?;
    let dataset = manifest
        .dataset(&program.dataset)
        .ok_or_else(|| lost("The dataset"))?;
    let project = &fs::canonicalize(".").map_err(|_| lost("The current directory"))?;
    let worker = &worker()?;
    #[cfg(target_os = "linux")]
    let signals = interrupts::listen().map_err(|error| {
        vec![Diagnostic::error(
            Code::RunFailed,
            format!("Cannot listen for cancellation: {}.", error.kind()),
        )]
    })?;
    #[cfg(target_os = "linux")]
    let cancel = signals.flag();
    #[cfg(not(target_os = "linux"))]
    let cancel = &std::sync::atomic::AtomicBool::new(false);
    let output = match action {
        Action::Preview(limit) => {
            let evaluation = Evaluation {
                project,
                manifest: &manifest,
                dataset,
                worker,
            };
            let result = evaluation
                .preview_cancellable(query, limit, cancel)
                .map_err(|error| vec![error])?;
            // An aggregation discards the order established by earlier sorts.
            let ordered = ir
                .nodes
                .iter()
                .rev()
                .find_map(|node| match node.operation {
                    Operation::Sort { .. } => Some(true),
                    Operation::Aggregate { .. } => Some(false),
                    _ => None,
                })
                .unwrap_or(false);
            return Ok(preview(result, limit, ordered));
        }
        Action::Run(path) => path,
    };
    let source_hash = geox::digest::bytes(&source);
    let semantic_hash = ir.semantic_hash();
    let result = Run {
        project,
        manifest: &manifest,
        dataset,
        source: file,
        output,
        worker,
    }
    .execute_cancellable(query, cancel)
    .map_err(|error| vec![error])?;
    let elapsed_ms = started.elapsed().as_millis();
    let counts = result.counts;
    let provenance = result.provenance;
    let policy = result.policy.terms();
    // Keep the operation order and type information. Expressions may contain
    // sensitive literals, so do not include the full IR or SQL.
    let operations: Vec<_> = ir.nodes.iter().map(|node| node.operation.name()).collect();
    let effects: BTreeSet<Effect> = ir
        .nodes
        .iter()
        .flat_map(|node| &node.effects)
        .copied()
        .collect();
    let mut run = json!({
        "version": RUN_VERSION,
        "source_hash": source_hash,
        "plan": {"semantic_hash": semantic_hash, "operations": operations, "effects": effects},
        "input": {
            "dataset": dataset.name, "format": dataset.format, "schema": ir.nodes[0].output,
            "bytes": provenance.input_bytes, "hash": provenance.input_hash,
            "hash_basis": "sealed_snapshot_after_copy",
        },
        "output": {
            "format": result.output_format, "schema": ir.nodes.last().expect("the IR has a scan").output,
            "bytes": result.output_bytes, "hash": result.output_hash,
        },
        "versions": {
            "compiler": env!("CARGO_PKG_VERSION"), "ir": ir.ir_version, "language": ir.language,
            "worker": provenance.worker, "job": JOB_VERSION,
            "duckdb": provenance.duckdb, "h3o": provenance.h3o,
        },
        "policy": {
            "granted": true, "network": policy.network,
            "max_input_bytes": policy.max_input_bytes, "max_output_rows": policy.max_output_rows,
            "timeout_ms": policy.timeout_ms, "memory_limit_bytes": MEMORY_LIMIT_BYTES,
            "max_reply_bytes": MAX_REPLY_BYTES,
        },
        "counts": counts,
        "occurrence": {"started_unix_ms": started_unix_ms, "elapsed_ms": elapsed_ms},
    });
    if let Some(inputs) = result.join_inputs {
        run["join_inputs"] = json!(inputs);
    }
    if counts.join.is_some()
        || ir.nodes[0]
            .output
            .iter()
            .any(|f| f.geometry.is_some_and(|g| g.kind != "Point"))
    {
        run["versions"]["geos"] = json!(geox::spatial::GEOS_VERSION);
    }
    Ok(Success {
        text: format!(
            "The result of `{file}` is in `{output}`.\n\
             input rows: {}\n\
             filtered: {}\n\
             invalid: {}\n\
             processed: {}\n\
             groups: {}\n\
             output rows: {}",
            counts.input,
            counts.filtered,
            counts.invalid,
            counts.processed,
            counts.groups,
            counts.output
        ),
        fields: vec![("counts", json!(counts)), ("run", run)],
    })
}

fn preview(result: Preview, requested: NonZeroU64, ordered: bool) -> Success {
    let policy = result.policy.terms();
    let total = result.counts.output;
    let returned = result.rows.len() as u64;
    let partial = returned < total;
    let label = if partial { "Partial" } else { "Complete" };
    let order = if ordered {
        "sorted"
    } else {
        "order unspecified"
    };
    let rows = serde_json::Value::Array(result.rows);
    let text = format!(
        "{label} preview, showing {returned} of {total} output rows ({order}).\n\
         First rows after full validation. No file written.\n{rows}"
    );
    let mut report = json!({
        "version": 2,
        "sampling": "output_prefix",
        "input_sampled": false,
        "ordered": ordered,
        "requested_limit": requested,
        "effective_limit": result.limit,
        "partial": partial,
        "returned": returned,
        "counts": result.counts,
        "rows": rows,
        "policy": {
            "network": policy.network,
            "write": !policy.write_roots.is_empty(),
            "max_input_bytes": policy.max_input_bytes,
            "max_output_rows": policy.max_output_rows,
            "timeout_ms": policy.timeout_ms,
            "max_reply_bytes": MAX_PREVIEW_BYTES,
            "memory_limit_bytes": MEMORY_LIMIT_BYTES,
        }
    });
    if let Some(inputs) = result.join_inputs {
        report["join_inputs"] = json!(inputs);
    }
    Success {
        text,
        fields: vec![("preview", report)],
    }
}

fn worker() -> Result<std::path::PathBuf, Vec<Diagnostic>> {
    // A link to `geox` elsewhere still finds the worker beside the real file.
    let executable = env::current_exe()
        .and_then(fs::canonicalize)
        .map_err(|_| lost("The path of the geox program"))?;
    let configured = env::var_os("GEOX_WORKER");
    find_worker(configured.as_deref(), Path::new(&executable)).map_err(|error| vec![error])
}

/// Something that was there a moment ago.
fn lost(what: &str) -> Vec<Diagnostic> {
    let message = format!("{what} cannot be found.");
    vec![Diagnostic::error(Code::RunFailed, message)]
}
