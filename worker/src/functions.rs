//! The SQL functions that the worker adds to DuckDB.

mod area;
mod distance;
mod point;
pub(crate) mod polygon;

use std::ffi::CString;
use std::panic::{catch_unwind, AssertUnwindSafe};

use h3o::{LatLng, Resolution};
use libduckdb_sys as ffi;

use crate::fault::COORDINATE_MARK;

#[cfg(test)]
mod h3_cache_tests;
mod hierarchy;
pub(crate) mod spatial;

pub struct Function {
    pub name: &'static str,
    pub parameters: &'static [ffi::duckdb_type],
    pub returns: ffi::duckdb_type,
    pub callback:
        unsafe extern "C" fn(ffi::duckdb_function_info, ffi::duckdb_data_chunk, ffi::duckdb_vector),
}

const DOUBLE: ffi::duckdb_type = ffi::DUCKDB_TYPE_DUCKDB_TYPE_DOUBLE;
const CELL: ffi::duckdb_type = ffi::DUCKDB_TYPE_DUCKDB_TYPE_UBIGINT;

/// The types here are what makes the column accesses of the callbacks sound.
pub const FUNCTIONS: &[Function] = &[
    area::PLANAR,
    area::SPHERICAL,
    distance::PLANAR,
    distance::GREAT_CIRCLE,
    point::AXIS,
    Function {
        name: "geox_h3",
        parameters: &[DOUBLE, DOUBLE, ffi::DUCKDB_TYPE_DUCKDB_TYPE_INTEGER],
        returns: CELL,
        callback: h3_chunk,
    },
    Function {
        name: "geox_h3_parent",
        parameters: &[CELL, ffi::DUCKDB_TYPE_DUCKDB_TYPE_INTEGER],
        returns: CELL,
        callback: hierarchy::parent,
    },
    Function {
        name: "geox_h3_measurable",
        parameters: &[CELL],
        returns: CELL,
        callback: hierarchy::measurable,
    },
    Function {
        name: "geox_h3_area",
        parameters: &[CELL],
        returns: DOUBLE,
        callback: hierarchy::area,
    },
    Function {
        name: "geox_h3_boundary",
        parameters: &[CELL],
        returns: ffi::DUCKDB_TYPE_DUCKDB_TYPE_VARCHAR,
        callback: hierarchy::boundary,
    },
    Function {
        name: "geox_degrees",
        parameters: &[DOUBLE, DOUBLE],
        returns: DOUBLE,
        callback: degrees_chunk,
    },
];

/// Domain: any latitude, longitude and resolution. The result is a valid cell
/// for a latitude in [-90, 90], a longitude in [-180, 180] and a resolution in
/// 0..=15, and an error for everything else, which includes NaN. O(1).
pub fn cell(lat: f64, lon: f64, resolution: i32) -> Result<u64, String> {
    degrees(lat, 90.0)?;
    degrees(lon, 180.0)?;
    let point = LatLng::new(lat, lon).map_err(|error| error.to_string())?;
    Ok(point.to_cell(checked_resolution(resolution)?).into())
}

fn checked_resolution(resolution: i32) -> Result<Resolution, String> {
    u8::try_from(resolution)
        .ok()
        .and_then(|number| Resolution::try_from(number).ok())
        .ok_or_else(|| format!("the H3 resolution {resolution} is outside 0 to 15"))
}

/// Returns `value` when it lies in [-max, max]. NaN and infinite values are
/// errors, also when `max` is not finite. O(1).
pub fn degrees(value: f64, max: f64) -> Result<f64, String> {
    if value.is_finite() && value.abs() <= max {
        Ok(value)
    } else {
        Err(format!(
            "the coordinate {value} is outside -{max} to {max} degrees"
        ))
    }
}

/// A direct-mapped cache local to one DuckDB input chunk. A hit must match
/// both coordinates bit for bit (including the sign of zero) and the resolution.
/// Collisions only evict a result. Never cache a failed domain check.
const CELL_SLOTS: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
struct CellKey {
    lat: u64,
    lon: u64,
    resolution: i32,
}

impl CellKey {
    fn slot(self) -> usize {
        // Rotate the axes differently to keep equal coordinates from cancelling.
        // Multiplicative hashing uses the high bits of the product.
        let bits = self.lat.rotate_left(17) ^ self.lon.rotate_left(29) ^ self.resolution as u64;
        (bits.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> (64 - CELL_SLOTS.ilog2())) as usize
    }
}

struct CellCache([Option<(CellKey, u64)>; CELL_SLOTS]);

impl CellCache {
    fn get(&mut self, lat: f64, lon: f64, resolution: i32) -> Result<u64, String> {
        let key = CellKey {
            lat: lat.to_bits(),
            lon: lon.to_bits(),
            resolution,
        };
        let slot = &mut self.0[key.slot()];
        if let Some((saved, value)) = *slot {
            if saved == key {
                return Ok(value);
            }
        }
        let value = cell(lat, lon, resolution)?;
        *slot = Some((key, value));
        Ok(value)
    }
}

unsafe extern "C" fn h3_chunk(
    info: ffi::duckdb_function_info,
    input: ffi::duckdb_data_chunk,
    output: ffi::duckdb_vector,
) {
    guard(info, || {
        // SAFETY: DuckDB passes a chunk and an output vector of the types that
        // FUNCTIONS declares for this callback.
        let (lat, lon, resolution, mut output) = unsafe {
            (
                Column::<f64>::new(input, 0),
                Column::<f64>::new(input, 1),
                Column::<i32>::new(input, 2),
                Output::<u64>::new(input, output),
            )
        };
        let mut cache = CellCache([None; CELL_SLOTS]);
        for row in 0..output.rows {
            let cell = match (lat.get(row), lon.get(row), resolution.get(row)) {
                (Some(lat), Some(lon), Some(resolution)) => Some(cache.get(lat, lon, resolution)?),
                _ => None,
            };
            output.set(row, cell);
        }
        Ok(())
    });
}

unsafe extern "C" fn degrees_chunk(
    info: ffi::duckdb_function_info,
    input: ffi::duckdb_data_chunk,
    output: ffi::duckdb_vector,
) {
    guard(info, || {
        // SAFETY: as in `h3_chunk`.
        let (value, max, mut output) = unsafe {
            (
                Column::<f64>::new(input, 0),
                Column::<f64>::new(input, 1),
                Output::<f64>::new(input, output),
            )
        };
        for row in 0..output.rows {
            let checked = match (value.get(row), max.get(row)) {
                (Some(value), Some(max)) => Some(degrees(value, max)?),
                _ => None,
            };
            output.set(row, checked);
        }
        Ok(())
    });
}

/// Reports an error or a panic of `body` to DuckDB. No panic leaves this
/// function, so none can reach the C++ frames above the callback.
fn guard(info: ffi::duckdb_function_info, body: impl FnOnce() -> Result<(), String>) {
    guard_with_marker(info, COORDINATE_MARK, body);
}

fn guard_with_marker(
    info: ffi::duckdb_function_info,
    marker: &str,
    body: impl FnOnce() -> Result<(), String>,
) {
    let message = match catch_unwind(AssertUnwindSafe(body)) {
        Ok(Ok(())) => return,
        Ok(Err(message)) => format!("{marker}{message}"),
        Err(_) => "a GeoX function panicked".to_owned(),
    };
    let message = CString::new(message).unwrap_or_default();
    // SAFETY: `info` is the live handle of this call, and DuckDB copies the text.
    unsafe { ffi::duckdb_scalar_function_set_error(info, message.as_ptr()) };
}

/// One argument of the chunk that a callback received.
struct Column<T> {
    data: *const T,
    validity: *mut u64,
    rows: usize,
}

impl<T: Copy> Column<T> {
    /// # Safety
    ///
    /// `chunk` must outlive the column, and its column `index` must be a flat
    /// vector of `T`. DuckDB flattens the chunk before it calls a C function.
    unsafe fn new(chunk: ffi::duckdb_data_chunk, index: u64) -> Self {
        // SAFETY: the caller guarantees a live chunk that has this column.
        unsafe {
            let vector = ffi::duckdb_data_chunk_get_vector(chunk, index);
            Column {
                data: ffi::duckdb_vector_get_data(vector).cast(),
                validity: ffi::duckdb_vector_get_validity(vector),
                rows: ffi::duckdb_data_chunk_get_size(chunk) as usize,
            }
        }
    }

    fn get(&self, row: usize) -> Option<T> {
        assert!(row < self.rows);
        // SAFETY: `row` is inside the chunk. A null validity mask means that
        // every row is valid, and only valid rows are read.
        unsafe {
            let valid = self.validity.is_null()
                || ffi::duckdb_validity_row_is_valid(self.validity, row as u64);
            valid.then(|| *self.data.add(row))
        }
    }
}

/// The result vector of a callback.
struct Output<T> {
    vector: ffi::duckdb_vector,
    data: *mut T,
    rows: usize,
}

impl<T> Output<T> {
    /// # Safety
    ///
    /// Both handles must outlive the output. `vector` must hold `T` and have
    /// room for the rows of `chunk`.
    unsafe fn new(chunk: ffi::duckdb_data_chunk, vector: ffi::duckdb_vector) -> Self {
        // SAFETY: the caller guarantees live handles.
        unsafe {
            Output {
                vector,
                data: ffi::duckdb_vector_get_data(vector).cast(),
                rows: ffi::duckdb_data_chunk_get_size(chunk) as usize,
            }
        }
    }

    fn set(&mut self, row: usize, value: Option<T>) {
        assert!(row < self.rows);
        // SAFETY: `row` is inside the vector, and the mask is made writable
        // before it is changed.
        unsafe {
            match value {
                Some(value) => self.data.add(row).write(value),
                None => {
                    ffi::duckdb_vector_ensure_validity_writable(self.vector);
                    let validity = ffi::duckdb_vector_get_validity(self.vector);
                    ffi::duckdb_validity_set_row_invalid(validity, row as u64);
                }
            }
        }
    }
}
