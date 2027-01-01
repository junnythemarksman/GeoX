//! Read a single 2D ISO WKB Point axis without a spatial extension.
//! Both axis calls run while staging the full sealed Parquet snapshot.

use super::{guard_with_marker, Column, Function, Output, DOUBLE};
use libduckdb_sys as ffi;

pub(super) const AXIS: Function = Function {
    name: "geox_wkb_axis",
    parameters: &[
        ffi::DUCKDB_TYPE_DUCKDB_TYPE_BLOB,
        ffi::DUCKDB_TYPE_DUCKDB_TYPE_INTEGER,
        DOUBLE,
    ],
    returns: DOUBLE,
    callback: axis_chunk,
};

fn axis(bytes: &[u8; 21], index: i32, limit: f64) -> Result<f64, String> {
    let axis = match index {
        0 => &bytes[5..13],
        1 => &bytes[13..21],
        _ => return Err("unknown WKB point axis".into()),
    };
    let number = axis.try_into().expect("one binary64 coordinate");
    let value = match bytes[..5] {
        [1, 1, 0, 0, 0] => f64::from_le_bytes(number),
        [0, 0, 0, 0, 1] => f64::from_be_bytes(number),
        _ => return Err("expected a 2D WKB Point".into()),
    };
    if value.is_finite() && limit.is_finite() && value.abs() <= limit {
        Ok(value)
    } else {
        Err("invalid WKB point coordinate".into())
    }
}

unsafe extern "C" fn axis_chunk(
    info: ffi::duckdb_function_info,
    input: ffi::duckdb_data_chunk,
    output: ffi::duckdb_vector,
) {
    guard_with_marker(info, crate::fault::WKB_POINT_MARK, || {
        // SAFETY: AXIS specifies each flat input and output vector type.
        let (wkb, index, limit, mut output) = unsafe {
            (
                Column::<ffi::duckdb_string_t>::new(input, 0),
                Column::<i32>::new(input, 1),
                Column::<f64>::new(input, 2),
                Output::<f64>::new(input, output),
            )
        };
        for row in 0..output.rows {
            let value = match (wkb.get(row), index.get(row), limit.get(row)) {
                (Some(mut blob), Some(index), Some(limit)) => {
                    // SAFETY: the blob is non-null. A 21-byte DuckDB string
                    // points to storage owned by the live chunk for this call.
                    if unsafe { ffi::duckdb_string_t_length(blob) } != 21 {
                        return Err("expected a 21-byte WKB Point".into());
                    }
                    // SAFETY: length is exactly 21 and u8 has byte alignment.
                    let bytes =
                        unsafe { &*ffi::duckdb_string_t_data(&mut blob).cast::<[u8; 21]>() };
                    Some(axis(bytes, index, limit)?)
                }
                _ => None,
            };
            output.set(row, value);
        }
        Ok(())
    });
}
