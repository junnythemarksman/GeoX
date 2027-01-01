//! The narrow GeoParquet 1.1 vector profile in spec/vector.md.

use geox::job::{Column, ColumnType};
use geox::registry::{WEB_MERCATOR_MAX_X, WEB_MERCATOR_MAX_Y};
use serde::de::{self, Deserialize, Deserializer, MapAccess, SeqAccess, Visitor};
use serde_json::{json, Map, Value};

use super::{texts, Engine, Fault, Outcome};

pub(super) fn is_geometry(column: &Column) -> bool {
    column.ty.geometry().is_some()
}

pub(super) fn limits(ty: ColumnType) -> (f64, f64) {
    match ty {
        ColumnType::Point | ColumnType::Polygon | ColumnType::MultiPolygon => (180.0, 90.0),
        ColumnType::WebMercator
        | ColumnType::WebMercatorPolygon
        | ColumnType::WebMercatorMultiPolygon => (WEB_MERCATOR_MAX_X, WEB_MERCATOR_MAX_Y),
        _ => unreachable!("only geometry inputs have coordinate limits"),
    }
}

pub(super) fn verify(engine: &Engine, path: &str, columns: &[Column]) -> Outcome<()> {
    // Bound both the number and size of strings crossing into Rust. Never
    // interpolate user metadata, names or paths. The path is a generated fd.
    let rows = texts(
        engine,
        &format!(
            "SELECT CASE WHEN octet_length(value) <= 1048576 THEN try(decode(value)) END
                  FROM parquet_kv_metadata('{path}') WHERE key = 'geo'::BLOB LIMIT 2"
        ),
    )?;
    let [row] = rows.as_slice() else {
        return Err(Fault::schema("expected a single geo metadata entry"));
    };
    let Strict(metadata) = serde_json::from_str(&row[0])
        .map_err(|_| Fault::schema("invalid GeoParquet metadata JSON"))?;
    if !matches_manifest(&metadata, columns) {
        return Err(Fault::schema(
            "unsupported or mismatched GeoParquet geometry metadata",
        ));
    }
    Ok(())
}

fn matches_manifest(metadata: &Value, columns: &[Column]) -> bool {
    let Some(root) = metadata.as_object() else {
        return false;
    };
    if root.keys().any(|k| {
        !matches!(
            k.as_str(),
            "version" | "primary_column" | "columns" | "creator"
        )
    }) {
        return false;
    }
    if let Some(creator) = root.get("creator") {
        if !creator["library"].is_string() || !creator["version"].is_string() {
            return false;
        }
    }
    let Some(fields) = metadata["columns"].as_object() else {
        return false;
    };
    let Some(primary) = metadata["primary_column"].as_str() else {
        return false;
    };
    let points = columns.iter().filter(|c| is_geometry(c));
    metadata["version"] == "1.1.0"
        && fields.contains_key(primary)
        && fields.len() == points.clone().count()
        && points.clone().all(|c| {
            fields
                .get(&c.name)
                .is_some_and(|meta| matches_geometry(meta, c.ty))
        })
}

fn matches_geometry(meta: &Value, ty: ColumnType) -> bool {
    let Some(object) = meta.as_object() else {
        return false;
    };
    if meta["encoding"] != "WKB"
        || meta["geometry_types"] != json!([ty.geometry().expect("geometry").kind])
        || object.get("edges").is_some_and(|v| v != "planar")
        || object.keys().any(|k| {
            !matches!(
                k.as_str(),
                "encoding" | "geometry_types" | "edges" | "crs" | "bbox"
            )
        })
    {
        return false;
    }
    if let Some(bbox) = object.get("bbox") {
        let Some(values) = bbox.as_array() else {
            return false;
        };
        let (x, y) = limits(ty);
        if values.len() != 4
            || !values
                .iter()
                .zip([x, y, x, y])
                .all(|(v, max)| v.as_f64().is_some_and(|n| n.abs() <= max))
            || values[0].as_f64() > values[2].as_f64()
            || values[1].as_f64() > values[3].as_f64()
        {
            return false;
        }
    }
    // Only an omitted key has the CRS84 default. Verify the *whole*
    // definition, including datum, axes, units and projection parameters.
    let Some(crs) = object.get("crs") else {
        return ty.geometry().is_some_and(|g| g.crs == "OGC:CRS84");
    };
    let reference = match ty {
        ColumnType::Point | ColumnType::Polygon | ColumnType::MultiPolygon => {
            include_str!("crs/crs84.json")
        }
        ColumnType::WebMercator
        | ColumnType::WebMercatorPolygon
        | ColumnType::WebMercatorMultiPolygon => include_str!("crs/epsg3857.json"),
        _ => return false,
    };
    crs == &serde_json::from_str::<Value>(reference).expect("bundled PROJJSON")
}

// A plain serde_json::Value would silently take the last of two conflicting
// CRS definitions or axes. Reject repeated keys at every level, after escapes
// are decoded, and keep serde_json's default recursion limit.
struct Strict(Value);

impl<'de> Deserialize<'de> for Strict {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(Json).map(Strict)
    }
}

struct Json;
impl<'de> Visitor<'de> for Json {
    type Value = Value;
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GeoParquet JSON with unique object keys")
    }
    fn visit_map<A: MapAccess<'de>>(self, mut entries: A) -> Result<Value, A::Error> {
        let mut object = Map::new();
        while let Some((key, Strict(value))) = entries.next_entry()? {
            if object.insert(key, value).is_some() {
                return Err(de::Error::custom("duplicate key"));
            }
        }
        Ok(Value::Object(object))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut entries: A) -> Result<Value, A::Error> {
        let mut array = Vec::new();
        while let Some(Strict(value)) = entries.next_element()? {
            array.push(value);
        }
        Ok(Value::Array(array))
    }
    fn visit_str<E>(self, v: &str) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_bool<E>(self, v: bool) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }
    fn visit_i64<E>(self, v: i64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_u64<E>(self, v: u64) -> Result<Value, E> {
        Ok(v.into())
    }
    fn visit_f64<E>(self, v: f64) -> Result<Value, E> {
        Ok(v.into())
    }
}
