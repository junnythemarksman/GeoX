//! A small, typed relation of projected polygons carried in the program.
//! The compiler checks encoding and bounds. GEOS checks topology before scan.

use crate::registry::{WEB_MERCATOR_MAX_X, WEB_MERCATOR_MAX_Y};
use serde::{Deserialize, Serialize};

pub const MAX_ZONE_BYTES: u64 = 1 << 20;
pub const MAX_ZONES: usize = 64;
pub const MAX_VERTICES: usize = 4096;
pub const GEOS_C: &str = "/lib/x86_64-linux-gnu/libgeos_c.so.1.18.1";
pub const GEOS_CORE: &str = "/lib/x86_64-linux-gnu/libgeos.so.3.12.1";
pub const GEOS_VERSION: &str = "3.12.1-CAPI-1.18.1";

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Predicate {
    Within,
    Covers,
}

/// A join consumes either literal areas or the checked schema of one
/// additional CSV. Neither variant contains an authorized path.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum ZoneSource {
    Inline(Vec<Zone>),
    Dataset(Box<ZoneDataset>),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ZoneDataset {
    pub dataset: String,
    pub format: crate::manifest::Format,
    pub schema: Vec<ZoneField>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ZoneField {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: &'static str,
    pub nullable: bool,
}

impl ZoneDataset {
    pub fn from_manifest(dataset: &crate::manifest::Dataset) -> Option<Self> {
        use crate::manifest::{Format, ScalarType};
        if dataset.format != Format::Csv
            || dataset.schema.len() != 2
            || dataset.schema.iter().any(|f| {
                f.nullable
                    || f.scalar != ScalarType::String
                    || !matches!(f.name.as_str(), "label" | "coordinates")
            })
        {
            return None;
        }
        Some(Self {
            dataset: dataset.name.clone(),
            format: dataset.format,
            schema: dataset
                .schema
                .iter()
                .map(|f| ZoneField {
                    name: f.name.clone(),
                    ty: "String",
                    nullable: false,
                })
                .collect(),
        })
    }
}

pub type Polygon = Vec<Vec<[f64; 2]>>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Zone {
    pub label: String,
    /// Normalized MultiPolygon coordinates, XY in EPSG:3857 metres.
    pub coordinates: Vec<Polygon>,
}

impl Zone {
    pub fn parse(label: &str, text: &str) -> Result<Self, &'static str> {
        let coordinates = serde_json::from_str::<Vec<Polygon>>(text)
            .or_else(|_| serde_json::from_str::<Polygon>(text).map(|part| vec![part]))
            .map_err(|_| "Expected Polygon or MultiPolygon coordinates with XY pairs.")?;
        Ok(Self {
            label: label.to_owned(),
            coordinates,
        })
    }

    /// Little-endian OGC MultiPolygon WKB. The compiler and worker both
    /// validate the vertex budget, so no component count can exceed u32.
    pub fn wkb(&self) -> Vec<u8> {
        let mut bytes = vec![1, 6, 0, 0, 0];
        bytes.extend((self.coordinates.len() as u32).to_le_bytes());
        for polygon in &self.coordinates {
            bytes.extend([1, 3, 0, 0, 0]);
            bytes.extend((polygon.len() as u32).to_le_bytes());
            for ring in polygon {
                bytes.extend((ring.len() as u32).to_le_bytes());
                for value in ring.iter().flatten() {
                    bytes.extend(value.to_le_bytes());
                }
            }
        }
        bytes
    }
}

pub fn validate(zones: &[Zone]) -> Result<(), &'static str> {
    if !(1..=MAX_ZONES).contains(&zones.len()) {
        return Err("Expected 1 to 64 zones.");
    }
    let mut budget = MAX_VERTICES;
    for zone in zones {
        if !(1..=128).contains(&zone.label.len()) || zone.label.chars().any(char::is_control) {
            return Err("A zone label must have 1 to 128 UTF-8 bytes without controls.");
        }
        if zone.coordinates.is_empty() || zone.coordinates.iter().any(Vec::is_empty) {
            return Err("Each zone must have a polygon and each polygon an exterior ring.");
        }
        for ring in zone.coordinates.iter().flatten() {
            budget = budget
                .checked_sub(ring.len())
                .ok_or("Zones exceed 4096 vertices.")?;
            if ring.len() < 4 || ring.first() != ring.last() {
                return Err("Each ring must be closed with at least four XY pairs.");
            }
            if ring
                .iter()
                .any(|[x, y]| !(x.abs() <= WEB_MERCATOR_MAX_X && y.abs() <= WEB_MERCATOR_MAX_Y))
            {
                return Err("Expected finite EPSG:3857 metres within the square map extent.");
            }
        }
    }
    Ok(())
}
