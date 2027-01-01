//! `geox run`: executes one source file. The work is in [`geox::run`].

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::Path;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use geox::diagnostics::{Code, Diagnostic};
use geox::ir::{lower, Effect};
use geox::job::JOB_VERSION;
use geox::run::{find_worker, refused, Run, MAX_REPLY_BYTES, MEMORY_LIMIT_BYTES};
use geox::sql::compile;
use serde_json::json;

use crate::check;
use crate::cli::Success;

/// Version of the `run` field, specified in spec/run.md.
const RUN_VERSION: u32 = 1;

/// Runs `file` after the checks and with the errors of `geox plan`, and writes
/// the result to `output`.
pub fn run(file: &str, output: &str) -> Result<Success, Vec<Diagnostic>> {
    let started = Instant::now();
    let started_unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|duration| duration.as_millis());
    let (program, manifest, source) = check::load_source(file)?;
    let ir = lower(&program, &manifest, file)?;
    let query = compile(&ir).map_err(|refusal| vec![refused(file, &refusal)])?;
    let source_hash = geox::digest::bytes(&source);
    let semantic_hash = ir.semantic_hash();
    let dataset = manifest
        .dataset(&program.dataset)
        .ok_or_else(|| lost("The dataset"))?;
    let result = Run {
        project: &fs::canonicalize(".").map_err(|_| lost("The current directory"))?,
        manifest: &manifest,
        dataset,
        source: file,
        output,
        worker: &worker()?,
    }
    .execute_report(query)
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
    let run = json!({
        "version": RUN_VERSION,
        "source_hash": source_hash,
        "plan": {"semantic_hash": semantic_hash, "operations": operations, "effects": effects},
        "input": {
            "dataset": dataset.name, "format": dataset.format, "schema": ir.nodes[0].output,
            "bytes": provenance.input_bytes, "hash": provenance.input_hash,
            "hash_basis": "descriptor_after_staging",
        },
        "output": {
            "format": "json", "schema": ir.nodes.last().expect("the IR has a scan").output,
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
