//! `geox run`: executes one source file. The work is in [`geox::run`].

use std::env;
use std::fs;
use std::path::Path;

use geox::diagnostics::{Code, Diagnostic};
use geox::ir::lower;
use geox::run::{find_worker, refused, Run};
use geox::sql::compile;
use serde_json::json;

use crate::check;
use crate::cli::Success;

/// Runs `file` after the checks and with the errors of `geox plan`, and writes
/// the result to `output`.
pub fn run(file: &str, output: &str) -> Result<Success, Vec<Diagnostic>> {
    let (program, manifest) = check::load(file)?;
    let ir = lower(&program, &manifest, file)?;
    let query = compile(&ir).map_err(|refusal| vec![refused(file, &refusal)])?;
    let counts = Run {
        project: &fs::canonicalize(".").map_err(|_| lost("The current directory"))?,
        manifest: &manifest,
        dataset: manifest
            .dataset(&program.dataset)
            .ok_or_else(|| lost("The dataset"))?,
        source: file,
        output,
        worker: &worker()?,
    }
    .execute(query)
    .map_err(|error| vec![error])?;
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
        field: ("counts", json!(counts)),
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
