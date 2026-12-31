//! H3 indexing as DuckDB scalar functions.

use std::error::Error;

use duckdb::core::{DataChunkHandle, LogicalTypeHandle, LogicalTypeId};
use duckdb::vscalar::{ScalarFunctionSignature, VScalar};
use duckdb::vtab::arrow::WritableVector;

/// Maps (latitude, longitude) in degrees and a resolution to an H3 index.
///
/// Domain: latitude in [-90, 90], longitude in [-180, 180], resolution in
/// 0..=15. Everything else, including NaN and infinities, returns `None`.
/// Time and space are O(1).
pub fn h3o_cell(lat: f64, lon: f64, resolution: i32) -> Option<u64> {
    check_domain(lat, lon)?;
    let resolution = h3o::Resolution::try_from(u8::try_from(resolution).ok()?).ok()?;
    let point = h3o::LatLng::new(lat, lon).ok()?;
    Some(u64::from(point.to_cell(resolution)))
}

/// The same mapping and domain, computed by the H3 C library.
#[cfg(feature = "h3c")]
pub fn h3c_cell(lat: f64, lon: f64, resolution: i32) -> Option<u64> {
    check_domain(lat, lon)?;
    let point = h3ron_h3_sys::LatLng {
        lat: lat.to_radians(),
        lng: lon.to_radians(),
    };
    let mut cell = 0;
    // SAFETY: both pointers refer to live, initialized values of the declared
    // types, and the function keeps neither of them.
    let status = unsafe { h3ron_h3_sys::latLngToCell(&point, resolution, &mut cell) };
    (status == 0).then_some(cell)
}

fn check_domain(lat: f64, lon: f64) -> Option<()> {
    ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)).then_some(())
}

fn fill_cells(
    input: &DataChunkHandle,
    output: &mut dyn WritableVector,
    to_cell: fn(f64, f64, i32) -> Option<u64>,
) -> Result<(), Box<dyn Error>> {
    let rows = input.len();
    let (lat, lon, resolution) = (
        input.flat_vector(0),
        input.flat_vector(1),
        input.flat_vector(2),
    );
    let mut cells = output.flat_vector();
    for row in 0..rows {
        if [&lat, &lon, &resolution]
            .iter()
            .any(|column| column.row_is_null(row as u64))
        {
            cells.set_null(row);
            continue;
        }
        // SAFETY: the registered signature fixes the column types, and `row` is
        // below the number of rows that DuckDB passed for this chunk.
        let cell = unsafe {
            to_cell(
                lat.as_slice_with_len::<f64>(rows)[row],
                lon.as_slice_with_len::<f64>(rows)[row],
                resolution.as_slice_with_len::<i32>(rows)[row],
            )
        };
        // The message leaves out the coordinate because it is location data.
        let cell = cell.ok_or("invalid coordinate or resolution")?;
        // SAFETY: the declared return type is UBIGINT and `row < rows`.
        unsafe { cells.as_mut_slice_with_len::<u64>(rows)[row] = cell };
    }
    Ok(())
}

fn signature() -> Vec<ScalarFunctionSignature> {
    vec![ScalarFunctionSignature::exact(
        vec![
            LogicalTypeId::Double.into(),
            LogicalTypeId::Double.into(),
            LogicalTypeId::Integer.into(),
        ],
        LogicalTypeHandle::from(LogicalTypeId::UBigint),
    )]
}

pub struct H3oCell;

impl VScalar for H3oCell {
    type State = ();

    fn invoke(
        _: &(),
        input: &mut DataChunkHandle,
        output: &mut dyn WritableVector,
    ) -> Result<(), Box<dyn Error>> {
        fill_cells(input, output, h3o_cell)
    }

    fn signatures() -> Vec<ScalarFunctionSignature> {
        signature()
    }
}

#[cfg(feature = "h3c")]
pub struct H3cCell;

#[cfg(feature = "h3c")]
impl VScalar for H3cCell {
    type State = ();

    fn invoke(
        _: &(),
        input: &mut DataChunkHandle,
        output: &mut dyn WritableVector,
    ) -> Result<(), Box<dyn Error>> {
        fill_cells(input, output, h3c_cell)
    }

    fn signatures() -> Vec<ScalarFunctionSignature> {
        signature()
    }
}
