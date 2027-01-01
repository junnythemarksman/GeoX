//! Runs one job from its input file to its reply.

use std::mem::size_of;

use geox::job::{Failure, Job, OutputColumn, Provenance, Reply, JOB_VERSION};
use serde_json::Value;

use crate::engine::{Engine, DUCKDB_VERSION};
use crate::fault::{Fault, Outcome};
use crate::{input, probe};

// Exact dependency pin, checked against worker/Cargo.toml in the fixture test.
const H3O_VERSION: &str = "0.12.0";

pub fn run(job: &Job) -> Outcome<Reply> {
    if job.version != JOB_VERSION {
        return Err(Fault::engine(format!(
            "the worker runs jobs of version {JOB_VERSION} and not {}",
            job.version
        )));
    }
    let engine = Engine::open(job.memory_limit_bytes)?;
    execute(engine, job)
}

pub(crate) fn execute(engine: Engine, job: &Job) -> Outcome<Reply> {
    probe::verify(&engine, job.input.format)?;
    let (input_bytes, input_hash) = input::load(
        &engine,
        &job.input,
        &job.query.input_columns,
        job.max_input_bytes,
    )?;
    engine.lock_down()?;

    let query = &job.query;
    let rows = collect(
        &engine,
        &query.sql,
        &query.output,
        job.max_rows,
        job.memory_limit_bytes,
    )?;
    Ok(Reply::Done {
        provenance: Provenance {
            input_bytes,
            input_hash,
            worker: env!("CARGO_PKG_VERSION").into(),
            duckdb: DUCKDB_VERSION.into(),
            h3o: H3O_VERSION.into(),
        },
        rows,
        input_rows: count(&engine, "SELECT count(*) FROM input")?,
        processed_rows: count(&engine, &query.processed_sql)?,
        groups: query
            .groups_sql
            .as_ref()
            .map(|sql| count(&engine, sql))
            .transpose()?,
    })
}

/// DuckDB does not see the memory of the collected rows. An estimate of it must
/// stay within `max_bytes` as well.
fn collect(
    engine: &Engine,
    sql: &str,
    output: &[OutputColumn],
    max_rows: u64,
    max_bytes: u64,
) -> Outcome<Vec<Vec<Value>>> {
    let mut source = engine.select(sql)?;
    if source.columns() != output.len() {
        return Err(Fault::engine(format!(
            "the query returns {} columns and the job names {}",
            source.columns(),
            output.len()
        )));
    }
    let mut rows = Vec::new();
    let mut bytes = 0_u64;
    while let Some(chunk) = source.next_chunk()? {
        if (rows.len() + chunk.len()) as u64 > max_rows {
            return Err(Fault::new(
                Failure::RowLimit,
                format!("the result has more than {max_rows} rows"),
            ));
        }
        for mut row in chunk {
            bytes += size_of::<Vec<Value>>() as u64;
            for (value, column) in row.iter_mut().zip(output) {
                bytes += size_of::<Value>() as u64;
                if let Value::String(text) = value {
                    // Parsed JSON takes about 13 times the space of its text
                    // for a GeoJSON point.
                    let factor = if column.json { 16 } else { 1 };
                    bytes += text.len() as u64 * factor;
                }
            }
            if bytes > max_bytes {
                return Err(Fault::new(
                    Failure::Memory,
                    format!("the result does not fit in {max_bytes} bytes"),
                ));
            }
            for (value, column) in row.iter_mut().zip(output) {
                if column.json {
                    embed(value, &column.name)?;
                }
            }
            rows.push(row);
        }
    }
    Ok(rows)
}

/// Replaces JSON text by the value that it holds.
fn embed(value: &mut Value, name: &str) -> Outcome<()> {
    let parsed = match &*value {
        Value::Null => return Ok(()),
        Value::String(text) => serde_json::from_str(text).ok(),
        _ => None,
    };
    *value = parsed
        .ok_or_else(|| Fault::engine(format!("the result column {name:?} does not hold JSON")))?;
    Ok(())
}

fn count(engine: &Engine, sql: &str) -> Outcome<u64> {
    let mut rows = engine.select(sql)?;
    let first = rows.next_chunk()?.unwrap_or_default();
    match (&first[..], rows.next_chunk()?) {
        ([row], None) if row.len() == 1 => row[0].as_u64(),
        _ => None,
    }
    .ok_or_else(|| Fault::engine("a count query must return one BIGINT that is not negative"))
}
