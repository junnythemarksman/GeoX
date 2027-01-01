//! RFC 7946 FeatureCollection serialization. A typed source column
//! becomes geometry. Every other field becomes a property under its own name.

use super::OutputColumn;
use crate::{job::ColumnType, spatial::PolygonGeometry};
use serde::{Serialize, Serializer};
use serde_json::Value;
use std::io::{self, Write};

pub(super) fn geometry_column(columns: &[OutputColumn]) -> Option<usize> {
    let mut geometry = columns.iter().enumerate().filter(|(_, c)| c.json);
    let (index, column) = geometry.next()?;
    (column.storage?.geometry()?.crs == "OGC:CRS84" && geometry.next().is_none()).then_some(index)
}

#[derive(Serialize)]
struct Feature<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    geometry: Geometry,
    properties: Properties<'a>,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Geometry {
    Point(Point),
    Polygon(PolygonGeometry),
}

pub(super) fn polygon(value: &Value, ty: ColumnType) -> io::Result<PolygonGeometry> {
    let invalid = io::ErrorKind::InvalidData;
    let meta = ty.geometry().ok_or(invalid)?;
    if value["type"] != meta.kind {
        return Err(invalid.into());
    }
    let polygon =
        <PolygonGeometry as serde::Deserialize>::deserialize(value).map_err(|_| invalid)?;
    polygon
        .check(meta.crs == "OGC:CRS84")
        .map_err(|_| invalid)?;
    Ok(polygon)
}

#[derive(Serialize)]
struct Point {
    #[serde(rename = "type")]
    kind: &'static str,
    coordinates: [f64; 2],
}

pub(super) fn coordinates(value: &Value) -> Option<[f64; 2]> {
    let fields = value.as_object()?;
    let lon = fields.get("lon")?.as_f64()?;
    let lat = fields.get("lat")?.as_f64()?;
    (fields.len() == 2 && lon.abs() <= 180.0 && lat.abs() <= 90.0).then_some([lon, lat])
}

struct Properties<'a> {
    columns: &'a [OutputColumn],
    row: &'a [Value],
}

impl Serialize for Properties<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(
            self.columns
                .iter()
                .zip(self.row)
                .filter(|(column, _)| !column.json)
                .map(|(column, value)| (&column.name, value)),
        )
    }
}

pub(super) fn write(
    out: &mut impl Write,
    columns: &[OutputColumn],
    rows: &[Vec<Value>],
    index_of_geometry: usize,
) -> io::Result<()> {
    // Write one feature at a time. Avoid constructing a second tree of all
    // records and keep publication atomic if a later record is malformed.
    out.write_all(br#"{"type":"FeatureCollection","features":["#)?;
    for (index, row) in rows.iter().enumerate() {
        let value = &row[index_of_geometry];
        let geometry = match columns[index_of_geometry].storage {
            Some(ColumnType::Point) => Geometry::Point(Point {
                kind: "Point",
                coordinates: coordinates(value).ok_or(io::ErrorKind::InvalidData)?,
            }),
            Some(ty @ (ColumnType::Polygon | ColumnType::MultiPolygon)) => {
                Geometry::Polygon(polygon(value, ty)?)
            }
            _ => return Err(io::ErrorKind::InvalidData.into()),
        };
        let feature = Feature {
            kind: "Feature",
            geometry,
            properties: Properties { columns, row },
        };
        if index != 0 {
            out.write_all(b",")?;
        }
        serde_json::to_writer(&mut *out, &feature)?;
    }
    out.write_all(b"]}")
}

#[test]
fn only_complete_geographic_points_export() {
    use serde_json::json;
    assert_eq!(
        coordinates(&json!({"lat":45, "lon":40})),
        Some([40.0, 45.0])
    );
    for value in [
        Value::Null,
        json!({"x":40, "y":45}),
        json!({"lat":0}),
        json!({"lon":"12","lat":0}),
        json!({"lon":181,"lat":0}),
        json!({"lon":0,"lat":-91}),
        json!({"lon":0,"lat":0,"z":1}),
    ] {
        assert_eq!(coordinates(&value), None);
    }
}
