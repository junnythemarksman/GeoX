//! H3 operations on checked cell IDs. All three callbacks propagate the SQL
//! NULL used internally while the worker checks invalid coordinates.

use h3o::{CellIndex, LatLng, Resolution};
use libduckdb_sys as ffi;

use super::{checked_resolution, degrees, guard, Column, Output};

fn index(raw: u64) -> Result<CellIndex, String> {
    CellIndex::try_from(raw).map_err(|error| error.to_string())
}

pub(super) unsafe extern "C" fn parent(
    info: ffi::duckdb_function_info,
    input: ffi::duckdb_data_chunk,
    output: ffi::duckdb_vector,
) {
    guard(info, || {
        // SAFETY: FUNCTIONS declares (UBIGINT, INTEGER) -> UBIGINT.
        let (cells, levels, mut output) = unsafe {
            (
                Column::<u64>::new(input, 0),
                Column::<i32>::new(input, 1),
                Output::<u64>::new(input, output),
            )
        };
        for row in 0..output.rows {
            let value = match (cells.get(row), levels.get(row)) {
                (Some(raw), Some(level)) => {
                    let cell = index(raw)?;
                    let parent = cell.parent(checked_resolution(level)?).ok_or_else(|| {
                        "the parent resolution exceeds the cell resolution".to_owned()
                    })?;
                    Some(parent.into())
                }
                _ => None,
            };
            output.set(row, value);
        }
        Ok(())
    });
}

/// Return NULL outside the tested domain. A separate branch checks precisely
/// the rows that reach the operation even if DuckDB prunes its result.
pub(super) unsafe extern "C" fn measurable(
    info: ffi::duckdb_function_info,
    input: ffi::duckdb_data_chunk,
    output: ffi::duckdb_vector,
) {
    guard(info, || {
        // SAFETY: FUNCTIONS declares (UBIGINT) -> UBIGINT.
        let (cells, mut output) = unsafe {
            (
                Column::<u64>::new(input, 0),
                Output::<u64>::new(input, output),
            )
        };
        for row in 0..output.rows {
            let cell = cells.get(row).map(index).transpose()?;
            let supported = cell.filter(|cell| {
                cell.resolution() <= Resolution::Two || LatLng::from(*cell).lat().abs() <= 85.0
            });
            output.set(row, supported.map(u64::from));
        }
        Ok(())
    });
}

pub(super) unsafe extern "C" fn area(
    info: ffi::duckdb_function_info,
    input: ffi::duckdb_data_chunk,
    output: ffi::duckdb_vector,
) {
    guard(info, || {
        // SAFETY: FUNCTIONS declares (UBIGINT) -> DOUBLE.
        let (cells, mut output) = unsafe {
            (
                Column::<u64>::new(input, 0),
                Output::<f64>::new(input, output),
            )
        };
        for row in 0..output.rows {
            let area = cells
                .get(row)
                .map(index)
                .transpose()?
                .map(CellIndex::area_m2);
            if area.is_some_and(|a| !a.is_finite() || a <= 0.0) {
                return Err("H3 returned an invalid cell area".to_owned());
            }
            output.set(row, area);
        }
        Ok(())
    });
}

fn ring(cell: CellIndex) -> Result<String, String> {
    let vertices = cell.boundary();
    let mut pairs = Vec::with_capacity(vertices.len() + 1);
    for vertex in vertices.iter().chain(vertices.first()) {
        pairs.push([degrees(vertex.lng(), 180.0)?, degrees(vertex.lat(), 90.0)?]);
    }
    serde_json::to_string(&pairs).map_err(|error| error.to_string())
}

pub(super) unsafe extern "C" fn boundary(
    info: ffi::duckdb_function_info,
    input: ffi::duckdb_data_chunk,
    output: ffi::duckdb_vector,
) {
    guard(info, || {
        // SAFETY: FUNCTIONS declares (UBIGINT) -> VARCHAR.
        let (cells, mut output) = unsafe {
            (
                Column::<u64>::new(input, 0),
                Output::<ffi::duckdb_string_t>::new(input, output),
            )
        };
        for row in 0..output.rows {
            let Some(raw) = cells.get(row) else {
                output.set(row, None);
                continue;
            };
            let text = ring(index(raw)?)?;
            // SAFETY: DuckDB copies these UTF-8 bytes into this live VARCHAR
            // vector, and the row is within the chunk.
            unsafe {
                ffi::duckdb_vector_assign_string_element_len(
                    output.vector,
                    row as u64,
                    text.as_ptr().cast(),
                    text.len() as u64,
                );
            }
        }
        Ok(())
    });
}
