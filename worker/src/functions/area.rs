//! Area of staged polygons. The WKB reader checks bounds, closure, geometry
//! kind and GEOS validity before any row can reach these callbacks.

use libduckdb_sys as ffi;

use super::{guard_with_marker, polygon, Column, Function, Output, DOUBLE};

mod planar;
mod spherical;

pub(super) const PLANAR: Function = Function {
    name: "geox_planar_area",
    parameters: &[ffi::DUCKDB_TYPE_DUCKDB_TYPE_VARCHAR],
    returns: DOUBLE,
    callback: area::<false>,
};

pub(super) const SPHERICAL: Function = Function {
    name: "geox_spherical_area",
    callback: area::<true>,
    ..PLANAR
};

unsafe extern "C" fn area<const SPHERE: bool>(
    info: ffi::duckdb_function_info,
    input: ffi::duckdb_data_chunk,
    output: ffi::duckdb_vector,
) {
    guard_with_marker(info, crate::fault::AREA_MARK, || {
        // SAFETY: both callbacks take a flat VARCHAR and return DOUBLE.
        let (geometry, mut output) = unsafe {
            (
                Column::<ffi::duckdb_string_t>::new(input, 0),
                Output::<f64>::new(input, output),
            )
        };
        for row in 0..output.rows {
            let value = if let Some(mut blob) = geometry.get(row) {
                // SAFETY: blob belongs to this live input chunk.
                let parts = unsafe { polygon::decode(&mut blob)? };
                Some(if SPHERE {
                    spherical::measure(&parts)?
                } else {
                    planar::measure(&parts)?
                })
            } else {
                None
            };
            output.set(row, value);
        }
        Ok(())
    });
}
