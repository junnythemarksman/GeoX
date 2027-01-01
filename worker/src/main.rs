//! Runs one GeoX job on DuckDB. [`geox::job`] documents the protocol.

#![deny(unsafe_op_in_unsafe_fn, clippy::undocumented_unsafe_blocks)]

mod engine;
mod fault;
mod functions;
mod input;
mod probe;
mod run;
#[cfg(test)]
mod tests;

use std::io::{self, Read, Write};

use geox::job::{Job, Reply};

use fault::{Fault, Outcome};

/// Far above any job that the compiler writes.
const MAX_JOB_BYTES: u64 = 64 << 20;

fn main() -> io::Result<()> {
    let reply = read_job(io::stdin().lock())
        .and_then(|job| run::run(&job))
        .unwrap_or_else(failed_reply);
    let mut output = io::BufWriter::new(io::stdout().lock());
    serde_json::to_writer(&mut output, &reply)?;
    output.flush()
}

fn failed_reply(fault: Fault) -> Reply {
    // Engine errors may quote records or column names. The CLI needs only
    // the typed failure, but protocol 8 still requires the message field.
    drop(fault.message);
    Reply::Failed {
        failure: fault.failure,
        message: String::new(),
    }
}

fn read_job(input: impl Read) -> Outcome<Job> {
    let mut bytes = Vec::new();
    input
        .take(MAX_JOB_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| Fault::engine(format!("cannot read the job: {error}")))?;
    if bytes.len() as u64 > MAX_JOB_BYTES {
        return Err(Fault::engine("the job is too large"));
    }
    serde_json::from_slice(&bytes)
        .map_err(|error| Fault::engine(format!("the job is not valid: {error}")))
}
