//! Runs one job from its input file to its reply.

use std::mem::size_of;

use geox::job::{Failure, Job, Parameter, Provenance, Reply, JOB_VERSION};
use serde_json::Value;

use crate::engine::{Bindings, Engine, DUCKDB_VERSION};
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
    if let Some(left) = job.zone_scan_for {
        probe::verify(&engine, left)?;
        return read_zones(&engine, job);
    }
    if let Some(join) = &job.query.join {
        engine.register_join(join)?;
    }
    if job.query.input_columns.iter().any(|c| c.ty.is_polygon()) {
        engine.register_polygon()?;
        probe::polygon(&engine)?;
    }
    let (input_bytes, input_hash) = input::load(
        &engine,
        &job.input,
        &job.query.input_columns,
        job.max_input_bytes,
    )?;
    engine.lock_down()?;
    if let Some(join) = job
        .query
        .join
        .as_ref()
        .filter(|join| join.dataset.is_some())
    {
        // Preserve each right row as an ordinal, including duplicate labels.
        let labels = join
            .zones
            .iter()
            .map(|zone| Parameter::String(zone.label.clone()))
            .collect::<Vec<_>>();
        let values = (0..labels.len())
            .map(|i| format!("({i}, CAST(${} AS VARCHAR))", i + 1))
            .collect::<Vec<_>>()
            .join(", ");
        engine.execute_bound(
            &format!("CREATE TEMP TABLE geox_zones AS SELECT * FROM (VALUES {values})"),
            &labels,
        )?;
    }

    let query = &job.query;
    let (rows, output_rows) = collect(&engine, job)?;
    let processed_rows = count(&engine, &query.processed_sql, &query.parameters)?;
    let join = query
        .join
        .as_ref()
        .map(|query| {
            join_counts(
                &engine,
                &query.counts_sql,
                &job.query.parameters,
                processed_rows,
            )
        })
        .transpose()?;
    Ok(Reply::Done {
        provenance: provenance(input_bytes, input_hash),
        rows,
        output_rows,
        input_rows: count(&engine, "SELECT count(*) FROM input", &[])?,
        processed_rows,
        join,
        groups: query
            .groups_sql
            .as_ref()
            .map(|sql| count(&engine, sql, &query.parameters))
            .transpose()?,
    })
}

/// DuckDB does not see the memory of the collected rows. An estimate of it must
/// stay within `max_bytes` as well.
fn collect(engine: &Engine, job: &Job) -> Outcome<(Vec<Vec<Value>>, u64)> {
    let max_rows = job.max_rows;
    let max_bytes = job.memory_limit_bytes;
    let keep = job.preview_limit.unwrap_or(max_rows);
    let output = &job.query.output;
    let mut source = engine.select_bound(&job.query.sql, Bindings::All(&job.query.parameters))?;
    if source.columns() != output.len() {
        return Err(Fault::engine(format!(
            "the query returns {} columns and the job names {}",
            source.columns(),
            output.len()
        )));
    }
    let mut rows = Vec::new();
    let mut total = 0_u64;
    let mut bytes = 0_u64;
    // The compiler appends validation branches with UNION ALL. A SQL LIMIT
    // or an early return here could hide an error after the preview prefix.
    while let Some(chunk) = source.next_chunk()? {
        if chunk.len() as u64 > max_rows - total {
            return Err(Fault::new(
                Failure::RowLimit,
                format!("the result has more than {max_rows} rows"),
            ));
        }
        total += chunk.len() as u64;
        for mut row in chunk {
            let retain = (rows.len() as u64) < keep;
            let mut row_bytes = size_of::<Vec<Value>>() as u64;
            for (value, column) in row.iter_mut().zip(output) {
                row_bytes += size_of::<Value>() as u64;
                if let Value::String(text) = value {
                    // Parsed JSON takes about 13 times the space of its text
                    // for a GeoJSON point.
                    let factor = if column.json { 16 } else { 1 };
                    row_bytes += text.len() as u64 * factor;
                }
            }
            if row_bytes > max_bytes - bytes {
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
            if retain {
                bytes += row_bytes;
                rows.push(row);
            }
        }
    }
    Ok((rows, total))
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

fn count(engine: &Engine, sql: &str, parameters: &[Parameter]) -> Outcome<u64> {
    let mut rows = engine.select_bound(sql, Bindings::Prefix(parameters))?;
    let first = rows.next_chunk()?.unwrap_or_default();
    match (&first[..], rows.next_chunk()?) {
        ([row], None) if row.len() == 1 => row[0].as_u64(),
        _ => None,
    }
    .ok_or_else(|| Fault::engine("a count query must return one BIGINT that is not negative"))
}

fn join_counts(
    engine: &Engine,
    sql: &str,
    parameters: &[Parameter],
    left: u64,
) -> Outcome<geox::job::JoinCounts> {
    let mut rows = engine.select_bound(sql, Bindings::Prefix(parameters))?;
    let first = rows.next_chunk()?.unwrap_or_default();
    let error = || Fault::engine("expected three spatial join counts");
    let [row] = &first[..] else {
        return Err(error());
    };
    let [matched, multi, pairs] = &row[..] else {
        return Err(error());
    };
    if rows.next_chunk()?.is_some() {
        return Err(error());
    }
    let matched = matched.as_u64().ok_or_else(error)?;
    Ok(geox::job::JoinCounts {
        left,
        matched,
        unmatched: left.checked_sub(matched).ok_or_else(error)?,
        multi_match: multi.as_u64().ok_or_else(error)?,
        pairs: pairs.as_u64().ok_or_else(error)?,
    })
}

fn provenance(input_bytes: u64, input_hash: String) -> Provenance {
    Provenance {
        input_bytes,
        input_hash,
        worker: env!("CARGO_PKG_VERSION").into(),
        duckdb: DUCKDB_VERSION.into(),
        h3o: H3O_VERSION.into(),
    }
}

/// First half of a file-backed join. The sandbox exposes only the zones CSV.
/// The point worker checks polygon validity before reading its own input.
fn read_zones(engine: &Engine, job: &Job) -> Outcome<Reply> {
    use geox::job::{Column, ColumnType, InputFormat};
    use geox::spatial::{validate, Zone, MAX_ZONES, MAX_ZONE_BYTES};

    let join = job
        .query
        .join
        .as_ref()
        .filter(|join| {
            join.dataset.is_some() && join.zones.is_empty() && job.input.format == InputFormat::Csv
        })
        .ok_or_else(|| Fault::engine("invalid zone job"))?;
    crate::functions::spatial::Session::probe(join.predicate)?;
    let columns = ["label", "coordinates"].map(|name| Column {
        name: name.into(),
        ty: ColumnType::String,
    });
    let (bytes, hash) = input::load(
        engine,
        &job.input,
        &columns,
        job.max_input_bytes.min(MAX_ZONE_BYTES),
    )?;
    engine.lock_down()?;
    let mut rows = engine.select(&format!("SELECT c1, c2 FROM input LIMIT {}", MAX_ZONES + 1))?;
    let mut zones = Vec::new();
    let invalid = || {
        Fault::new(
            Failure::InvalidZone,
            "expected a bounded projected zone relation",
        )
    };
    while let Some(chunk) = rows.next_chunk()? {
        for row in chunk {
            let [Value::String(label), Value::String(text)] = &row[..] else {
                return Err(invalid());
            };
            if zones.len() == MAX_ZONES {
                return Err(invalid());
            }
            zones.push(Zone::parse(label, text).map_err(|_| invalid())?);
        }
    }
    validate(&zones).map_err(|_| invalid())?;
    Ok(Reply::Zones {
        provenance: provenance(bytes, hash),
        zones,
    })
}
