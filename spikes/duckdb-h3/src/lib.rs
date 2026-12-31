use h3o::{LatLng, Resolution};

/// Fixed-resolution bridge for the fixture. Zero marks an invalid coordinate.
#[no_mangle]
pub extern "C" fn geox_cell_r2(lat: f64, lon: f64) -> u64 {
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        return 0;
    }
    LatLng::new(lat, lon)
        .map(|point| u64::from(point.to_cell(Resolution::Two)))
        .unwrap_or(0)
}
