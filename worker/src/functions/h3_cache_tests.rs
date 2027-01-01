use super::{cell, CellCache, CELL_SLOTS};
use crate::engine::Engine;

#[test]
fn repeated_coordinates_match_h3_c_at_the_domain_edges() {
    // H3 C 4.1.0 latLngToCell, coordinates converted from degrees to radians.
    let mut cache = CellCache([None; CELL_SLOTS]);
    for (lat, lon, resolution, expected) in [
        (90.0, 180.0, 15, 0x8f0326233ab0399),
        (-90.0, -180.0, 0, 0x80f3fffffffffff),
        (0.0, -180.0, 15, 0x8f7eb57221a2bb0),
        (0.0, 180.0, 3, 0x837eb5fffffffff),
        (0.0, 0.0, 4, 0x84754a9ffffffff),
        (-0.0, 0.0, 4, 0x84754a9ffffffff),
        (0.0, -0.0, 4, 0x84754a9ffffffff),
    ] {
        for _ in 0..2 {
            assert_eq!(cache.get(lat, lon, resolution), Ok(expected));
        }
    }
}

#[test]
fn collisions_and_resolution_changes_match_uncached_cells() {
    let mut cache = CellCache([None; CELL_SLOTS]);
    // More distinct cells than slots guarantees an eviction at resolution 15.
    for resolution in (0..=15).rev() {
        for lon in (0..=CELL_SLOTS).chain((0..=CELL_SLOTS).rev()) {
            let lon = lon as f64;
            assert_eq!(cache.get(0.0, lon, resolution), cell(0.0, lon, resolution));
        }
    }
}

#[test]
fn invalid_arguments_after_hits_still_fail_and_do_not_change_the_cache() {
    let mut cache = CellCache([None; CELL_SLOTS]);
    for _ in 0..2 {
        cache.get(0.0, 0.0, 0).unwrap();
    }
    let saved = cache.0;
    for (lat, lon, resolution) in [
        (f64::NAN, 0.0, 0),
        (0.0, f64::INFINITY, 0),
        (f64::NEG_INFINITY, 0.0, 0),
        (91.0, 0.0, 0),
        (0.0, -181.0, 0),
        (0.0, 0.0, -1),
        (0.0, 0.0, 16),
        (0.0, 0.0, 256),
    ] {
        let expected = cell(lat, lon, resolution).unwrap_err();
        assert_eq!(cache.get(lat, lon, resolution), Err(expected));
        assert!(cache.0 == saved);
    }
}

#[test]
fn h3_callback_matches_each_row_across_chunks_including_nulls() {
    let engine = Engine::open(1 << 30).unwrap();
    let mut rows = engine
        .select(
            "SELECT geox_h3(CASE WHEN i % 97 <> 0 THEN 45 END,
                            CASE WHEN i % 31 <> 0 THEN 40 END,
                            CASE WHEN i % 11 <> 0 THEN (i % 16)::INTEGER END)::BIGINT
             FROM range(4101) t(i)",
        )
        .unwrap();
    let mut i = 0;
    while let Some(chunk) = rows.next_chunk().unwrap() {
        for row in chunk {
            let expected = if i % 97 == 0 || i % 31 == 0 || i % 11 == 0 {
                None
            } else {
                Some(cell(45.0, 40.0, i % 16).unwrap())
            };
            assert_eq!(row[0], serde_json::json!(expected), "row {i}");
            i += 1;
        }
    }
    assert_eq!(i, 4101);
}
