//! What `geox run` and `geox preview` send to the worker and what comes back.
//!
//! The parent writes one [`Job`] as JSON to the worker's standard input and
//! closes it. The worker writes one [`Reply`] as JSON to standard output and
//! exits with status 0, also when the reply is a failure. Any other exit means
//! the worker itself broke. The parent enforces the timeout by ending it.
//!
//! Protocol 7 adds typed point inputs and optional spatial join counts and retains the protocol 5 requirement
//! to pass a pinned input and an empty, sealable memfd across exec.
//! The parent applies file and syscall restrictions before launching the
//! worker. DuckDB and the input digest consume the same sealed copy.
//!
//! The worker copies the input into a table named `input` that has exactly the
//! columns of [`Query::input_columns`] in that order, named `c1`, `c2` and so
//! on. A point expands to two DOUBLE columns `cN_x` and `cN_y`. The SQL
//! addresses them by position. A polygon occupies one validated VARCHAR
//! carrying its geometry kind and nested XY pairs. The worker then disables file access
//! and locks the configuration before it runs any SQL of the query. It defines
//! two functions for that SQL:
//!
//! - `geox_h3(lat DOUBLE, lon DOUBLE, resolution INTEGER) -> UBIGINT`
//! - `geox_degrees(value DOUBLE, max DOUBLE) -> DOUBLE`, which returns `value`
//!   and fails when it is outside `[-max, max]` or not finite.
//!
//! Both return null for a null argument and report a bad value as
//! [`Failure::Coordinate`].

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const JOB_VERSION: u32 = 8;

/// Bound the anonymous file separately from DuckDB and worker memory.
pub const MAX_SNAPSHOT_BYTES: u64 = 256 << 20;

/// Prefix for schema errors raised in DuckDB by both input staging and
/// compiled validation queries. The worker strips it to classify the failure.
pub const SCHEMA_MARK: &str = "geox-schema: ";

/// Exact error text raised by the SQL validation branch for Web Mercator.
pub const WEB_MERCATOR_MARK: &str = "geox-web-mercator: latitude outside map extent";

pub const H3_POLAR_MARK: &str = "geox-h3: polar cell outside measurement domain";

#[derive(Debug, Serialize, Deserialize)]
pub struct Job {
    pub version: u32,
    pub input: Input,
    /// In a zone scan, stage the right CSV and also probe this left format.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zone_scan_for: Option<InputFormat>,
    pub query: Query,
    /// Maximum size of the file when the worker opens it, in bytes.
    pub max_input_bytes: u64,
    /// More result rows than this is [`Failure::RowLimit`].
    pub max_rows: u64,
    /// A preview retains only the first N rows. It still checks the complete
    /// result against `max_rows` and all data contracts.
    pub preview_limit: Option<u64>,
    pub memory_limit_bytes: u64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Input {
    /// The worker's local /proc/self/fd/N path. No host filename is sent.
    pub path: String,
    /// Required by the worker. The parent pins the approved input with O_PATH.
    pub inherited_fd: Option<i32>,
    /// The sole writable file in the worker is an anonymous, non-executable
    /// memfd. The worker seals it before handing it to DuckDB.
    pub snapshot_fd: Option<i32>,
    pub format: InputFormat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputFormat {
    Csv,
    Parquet,
}

/// Literal values travel separately from the SQL. Type tags distinguish
/// integers from floats even when both represent a whole number.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub enum Parameter {
    Bool(bool),
    Int64(i64),
    Float64(f64),
    String(String),
}

/// The SQL of one program. It depends on the program and not on any data.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Query {
    /// The declared dataset fields. The input may hold them in any order.
    pub input_columns: Vec<Column>,
    /// In IR traversal order, numbered from $1. The result uses all of them.
    /// Each count uses the prefix belonging to its common table expressions.
    pub parameters: Vec<Parameter>,
    /// The result. Its columns are BIGINT, DOUBLE, BOOLEAN or VARCHAR only.
    pub sql: String,
    /// One BIGINT: the input rows that pass every filter before the first
    /// aggregation, or before a spatial join if present.
    pub processed_sql: String,
    /// One BIGINT: the rows that the aggregation produces. `None` without one.
    pub groups_sql: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub join: Option<JoinQuery>,
    /// The result columns, in the order of `sql`.
    pub output: Vec<OutputColumn>,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Column {
    pub name: String,
    pub ty: ColumnType,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColumnType {
    #[serde(rename = "Timestamp<UTC,ms>")]
    Timestamp,
    Float64,
    Int64,
    Bool,
    String,
    #[serde(rename = "Point<OGC:CRS84>")]
    Point,
    #[serde(rename = "Point<EPSG:3857>")]
    WebMercator,
    #[serde(rename = "Polygon<OGC:CRS84>")]
    Polygon,
    #[serde(rename = "MultiPolygon<OGC:CRS84>")]
    MultiPolygon,
    #[serde(rename = "Polygon<EPSG:3857>")]
    WebMercatorPolygon,
    #[serde(rename = "MultiPolygon<EPSG:3857>")]
    WebMercatorMultiPolygon,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputColumn {
    pub name: String,
    /// The column is VARCHAR that holds a JSON value, which the worker embeds.
    pub json: bool,
    /// Physical representation of a portable scalar or geometry. The CLI
    /// chooses this from the typed plan, never by inspecting a result row.
    #[serde(default)]
    pub storage: Option<ColumnType>,
    #[serde(default)]
    pub nullable: bool,
}

/// The complete supported XY interpretation of a vector field.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct GeometryMetadata {
    pub kind: &'static str,
    pub crs: &'static str,
    pub axes: [&'static str; 2],
    pub unit: &'static str,
    pub dimensions: u8,
    pub edges: &'static str,
}

impl ColumnType {
    /// Maps a GeoX type to its portable scalar or geometry representation.
    pub fn from_type(ty: crate::semantics::Type) -> Option<Self> {
        use crate::semantics::Type;
        Some(match ty {
            Type::Bool => ColumnType::Bool,
            Type::Int64 => ColumnType::Int64,
            Type::Float64 => ColumnType::Float64,
            Type::String => ColumnType::String,
            Type::Timestamp => ColumnType::Timestamp,
            Type::Polygon => ColumnType::Polygon,
            Type::MultiPolygon => ColumnType::MultiPolygon,
            Type::WebMercatorPolygon => ColumnType::WebMercatorPolygon,
            Type::WebMercatorMultiPolygon => ColumnType::WebMercatorMultiPolygon,
            Type::Point => ColumnType::Point,
            Type::WebMercator => ColumnType::WebMercator,
            _ => return None,
        })
    }

    pub fn geometry(self) -> Option<GeometryMetadata> {
        let kind = match self {
            Self::Point | Self::WebMercator => "Point",
            Self::Polygon | Self::WebMercatorPolygon => "Polygon",
            Self::MultiPolygon | Self::WebMercatorMultiPolygon => "MultiPolygon",
            _ => return None,
        };
        let (crs, axes, unit) = if matches!(self, Self::Point | Self::Polygon | Self::MultiPolygon)
        {
            ("OGC:CRS84", ["longitude", "latitude"], "degree")
        } else {
            ("EPSG:3857", ["easting", "northing"], "metre")
        };
        Some(GeometryMetadata {
            kind,
            crs,
            axes,
            unit,
            dimensions: 2,
            edges: "planar",
        })
    }

    pub fn is_polygon(self) -> bool {
        self.geometry().is_some_and(|g| g.kind != "Point")
    }
}

#[test]
fn point_input_does_not_require_the_polygon_runtime() {
    for ty in [ColumnType::Point, ColumnType::WebMercator] {
        assert!(!ty.is_polygon());
    }
    for ty in [
        ColumnType::Polygon,
        ColumnType::MultiPolygon,
        ColumnType::WebMercatorPolygon,
        ColumnType::WebMercatorMultiPolygon,
    ] {
        assert!(ty.is_polygon());
    }
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct JoinQuery {
    pub predicate: crate::spatial::Predicate,
    pub zones: Vec<crate::spatial::Zone>,
    /// Set for a file-backed join only. No host path crosses the boundary.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dataset: Option<String>,
    /// Filters or aggregations after the join can drop matched pairs.
    pub can_reduce_pairs: bool,
    /// Three BIGINTs for matched left rows, multiple matches, and pairs.
    pub counts_sql: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JoinCounts {
    pub left: u64,
    pub matched: u64,
    pub unmatched: u64,
    pub multi_match: u64,
    pub pairs: u64,
}

/// Facts that only the worker can collect from the opened file and its build.
#[derive(Debug, Serialize, Deserialize)]
pub struct Provenance {
    pub input_bytes: u64,
    pub input_hash: String,
    pub worker: String,
    pub duckdb: String,
    pub h3o: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum Reply {
    Zones {
        provenance: Provenance,
        zones: Vec<crate::spatial::Zone>,
    },
    Done {
        provenance: Provenance,
        /// One array per row, in the order of [`Query::output`].
        rows: Vec<Vec<Value>>,
        /// Full result cardinality, including rows omitted from a preview.
        output_rows: u64,
        input_rows: u64,
        processed_rows: u64,
        groups: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        join: Option<JoinCounts>,
    },
    Failed {
        failure: Failure,
        message: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Capability {
    DuckDb,
    Geos,
    H3,
    Distance,
    Area,
    Csv,
    Parquet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Failure {
    /// A required capability failed its check before opening the dataset.
    Unavailable(Capability),
    /// The opened file is larger than the allowed size.
    InputSize {
        bytes: u64,
    },
    /// The input names a column twice.
    DuplicateHeader,
    /// A declared column is missing or cannot be read as its declared type.
    Schema,
    /// An input point has malformed WKB or coordinates outside its declared CRS.
    WkbPoint,
    WkbPolygon,
    /// A geographic coordinate is outside its range.
    Coordinate,
    /// A valid geographic point is outside the projection domain.
    Projection,
    /// Boundary or area requested for an unsupported near-polar cell.
    H3Polar,
    /// A positive area could not be represented for a validated polygon.
    Area,
    InvalidZone,
    RowLimit,
    Memory,
    /// Any other error of the engine or of the input.
    Engine,
}
