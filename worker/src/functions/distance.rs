//! Distances only accept checked points. CRS and operation are fixed by
//! the compiler and each model has its own result type.

use libduckdb_sys as ffi;

use super::{guard, Column, Function, Output, DOUBLE};

pub(super) const RADIUS_M: f64 = 6_371_008.8;

pub(super) const PLANAR: Function = Function {
    name: "geox_planar_distance",
    parameters: &[DOUBLE; 4],
    returns: DOUBLE,
    callback: distance::<false>,
};

pub(super) const GREAT_CIRCLE: Function = Function {
    name: "geox_great_circle_distance",
    parameters: &[DOUBLE; 4],
    returns: DOUBLE,
    callback: distance::<true>,
};

/// Canonicalize the two representations of the date line and all
/// longitudes at a pole so that identical locations give exactly zero.
fn unit_vector(lon: f64, lat: f64) -> [f64; 3] {
    if lat.abs() == 90.0 {
        return [0.0, 0.0, lat.signum()];
    }
    let lon = if lon == -180.0 { 180.0 } else { lon };
    let (sin_lon, cos_lon) = lon.to_radians().sin_cos();
    let (sin_lat, cos_lat) = lat.to_radians().sin_cos();
    [cos_lat * cos_lon, cos_lat * sin_lon, sin_lat]
}

/// For unit vectors the chord and the length of their sum are twice the
/// sine and cosine of the half angle. atan2 retains precision near both
/// coincident and antipodal points, where acos of a dot product loses it.
fn great_circle(lon: f64, lat: f64, other_lon: f64, other_lat: f64) -> f64 {
    let [x, y, z] = unit_vector(lon, lat);
    let [u, v, w] = unit_vector(other_lon, other_lat);
    let chord = (x - u).hypot(y - v).hypot(z - w);
    let sum = (x + u).hypot(y + v).hypot(z + w);
    2.0 * RADIUS_M * chord.atan2(sum)
}

unsafe extern "C" fn distance<const SPHERE: bool>(
    info: ffi::duckdb_function_info,
    input: ffi::duckdb_data_chunk,
    output: ffi::duckdb_vector,
) {
    guard(info, || {
        // SAFETY: both registrations take four DOUBLEs and return DOUBLE.
        let (x, y, u, v, mut output) = unsafe {
            (
                Column::<f64>::new(input, 0),
                Column::<f64>::new(input, 1),
                Column::<f64>::new(input, 2),
                Column::<f64>::new(input, 3),
                Output::<f64>::new(input, output),
            )
        };
        for row in 0..output.rows {
            let value = match (x.get(row), y.get(row), u.get(row), v.get(row)) {
                (Some(x), Some(y), Some(u), Some(v)) => {
                    let metres = if SPHERE {
                        great_circle(x, y, u, v)
                    } else {
                        // The bounded square map keeps both differences finite.
                        (x - u).hypot(y - v)
                    };
                    if !metres.is_finite() {
                        return Err("distance outside the finite range".to_owned());
                    }
                    Some(metres)
                }
                // Invalid point coordinates are NULL until the compiler's
                // separate checks evaluate the rows reaching the operation.
                _ => None,
            };
            output.set(row, value);
        }
        Ok(())
    });
}
