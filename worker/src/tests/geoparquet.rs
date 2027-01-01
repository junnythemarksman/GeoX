//! Run real DuckDB-generated files through the sealed input reader.
use geox::job::{ColumnType, Failure};
use serde_json::json;

use super::{failure, job, rows, Engine, Folder, MEMORY};

const WKB: &str = "010100000000000000000044400000000000804640";
const BIG_ENDIAN: &str = "000000000140440000000000004046800000000000";
const META: &str = r#"{"version":"1.1.0","primary_column":"g","columns":{"g":{"encoding":"WKB","geometry_types":["Point"]}}}"#;

fn write(folder: &Folder, metadata: &str, select: &str) -> String {
    let path = folder.path("geo.parquet");
    let sql =
        format!("COPY ({select}) TO '{path}' (FORMAT parquet, KV_METADATA {{geo: '{metadata}'}})");
    Engine::open(MEMORY).unwrap().execute(&sql).unwrap();
    path
}

#[test]
fn both_byte_orders_are_decoded_in_xy_order() {
    use ColumnType::{Int64, Point};
    let folder = Folder::new();
    let path = write(
        &folder,
        META,
        &format!("SELECT unhex('{WKB}') AS g, 1 AS k UNION ALL SELECT unhex('{BIG_ENDIAN}'), 2"),
    );
    let request = job(
        path,
        &[("k", Int64), ("g", Point)],
        "SELECT c1, c2_x, c2_y FROM input ORDER BY c1",
        &["id", "lon", "lat"],
    );
    assert_eq!(
        rows(&request).unwrap(),
        json!([[1, 40.0, 45.0], [2, 40.0, 45.0]])
    );
}

#[test]
fn invalid_geometry_fails_during_staging_even_for_count() {
    let folder = Folder::new();
    for wkb in [
        WKB[..40].to_owned(),
        format!("{WKB}00"),
        format!("0102000000{}", &WKB[10..]),
        format!("01E9030000{}", &WKB[10..]),
        format!("0101000020{}", &WKB[10..]),
        format!("{}000000000000F87F", &WKB[..26]),
    ] {
        let path = write(
            &folder,
            META,
            &format!("SELECT unhex('{WKB}') AS g UNION ALL SELECT unhex('{wkb}')"),
        );
        let request = job(
            path,
            &[("g", ColumnType::Point)],
            "SELECT count(*) FROM input",
            &["n"],
        );
        assert_eq!(failure(&request).0, Failure::WkbPoint);
    }
}

#[test]
fn unknown_or_ambiguous_crs_cannot_fall_back_to_the_default() {
    let folder = Folder::new();
    for metadata in [
        META.replace("\"WKB\"", "\"WKB\",\"crs\":null"),
        META.replace("\"WKB\"", "\"WKB\",\"crs\":\"OGC:CRS84\""),
        META.replace(
            "\"WKB\"",
            r#""WKB","edges":"spherical","\u0065dges":"planar""#,
        ),
        META.replace("\"WKB\"", "\"WKB\",\"epoch\":2024.5"),
        META.replace("\"columns\":{", "\"columns\":{\"h\":{},"),
    ] {
        let path = write(&folder, &metadata, &format!("SELECT unhex('{WKB}') AS g"));
        let request = job(
            path,
            &[("g", ColumnType::Point)],
            "SELECT count(*) FROM input",
            &["n"],
        );
        assert_eq!(failure(&request).0, Failure::Schema);
    }
}
