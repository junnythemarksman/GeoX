//! The typed program and the checks that produce it, described in
//! spec/types.md.
//!
//! In a typed program every name is resolved, every expression has a type and
//! every rule of spec/grammar.ebnf, section 6, holds. It has no groups, and an
//! integer constant expression is one literal.

mod check;

use std::fmt;

use serde::{Serialize, Serializer};

pub use crate::syntax::ast::{CompareOp, SortDirection};

use crate::diagnostics::Span;
use crate::manifest::ScalarType;
use crate::registry::BuiltinId;

pub use check::check;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    Bool,
    Int64,
    Float64,
    String,
    Timestamp,
    /// A point in OGC:CRS84.
    Point,
    /// A projected point in EPSG:3857, in metres.
    WebMercator,
    Polygon,
    MultiPolygon,
    WebMercatorPolygon,
    WebMercatorMultiPolygon,
    /// An H3 cell with its resolution in `[0, 15]`.
    H3Cell(u8),
    /// A closed ring of H3 vertices in geographic degrees on the H3 sphere.
    H3Boundary,
    /// A finite area in square metres.
    Area,
    ProjectedArea,
    SphericalArea,
    /// A Euclidean distance in projected metres.
    ProjectedDistance,
    /// A great-circle distance in metres.
    SphericalDistance,
}

impl Type {
    pub(crate) fn is_point(self) -> bool {
        matches!(self, Self::Point | Self::WebMercator)
    }

    pub(crate) fn is_geometry(self) -> bool {
        self.is_point()
            || matches!(
                self,
                Self::H3Boundary
                    | Self::Polygon
                    | Self::MultiPolygon
                    | Self::WebMercatorPolygon
                    | Self::WebMercatorMultiPolygon
            )
    }
}

impl From<ScalarType> for Type {
    fn from(scalar: ScalarType) -> Self {
        match scalar {
            ScalarType::Bool => Self::Bool,
            ScalarType::Int64 => Self::Int64,
            ScalarType::Float64 => Self::Float64,
            ScalarType::String => Self::String,
            ScalarType::Timestamp => Self::Timestamp,
            ScalarType::Polygon => Self::Polygon,
            ScalarType::MultiPolygon => Self::MultiPolygon,
            ScalarType::WebMercatorPolygon => Self::WebMercatorPolygon,
            ScalarType::WebMercatorMultiPolygon => Self::WebMercatorMultiPolygon,
            ScalarType::Point => Self::Point,
            ScalarType::WebMercator => Self::WebMercator,
        }
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bool => f.write_str("Bool"),
            Self::Int64 => f.write_str("Int64"),
            Self::Float64 => f.write_str("Float64"),
            Self::String => f.write_str("String"),
            Self::Timestamp => f.write_str("Timestamp<UTC,ms>"),
            Self::Polygon => f.write_str("Polygon<OGC:CRS84>"),
            Self::MultiPolygon => f.write_str("MultiPolygon<OGC:CRS84>"),
            Self::WebMercatorPolygon => f.write_str("Polygon<EPSG:3857>"),
            Self::WebMercatorMultiPolygon => f.write_str("MultiPolygon<EPSG:3857>"),
            Self::Point => f.write_str("Point<OGC:CRS84>"),
            Self::WebMercator => f.write_str("Point<EPSG:3857>"),
            Self::H3Cell(resolution) => write!(f, "H3Cell<{resolution}>"),
            Self::H3Boundary => f.write_str("H3Boundary<OGC:CRS84>"),
            Self::Area => f.write_str("Area<m²>"),
            Self::ProjectedArea => f.write_str("ProjectedArea<m²>"),
            Self::SphericalArea => f.write_str("SphericalArea<m²>"),
            Self::ProjectedDistance => f.write_str("ProjectedDistance<m>"),
            Self::SphericalDistance => f.write_str("SphericalDistance<m>"),
        }
    }
}

/// A type with its nullability, written like a manifest type such as `Int64?`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ValueType {
    pub ty: Type,
    pub nullable: bool,
}

impl fmt::Display for ValueType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.ty, if self.nullable { "?" } else { "" })
    }
}

/// Names one field of one [`Program`]. Two fields can share a name when a
/// stage drops the first one, and they still have different IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FieldId(usize);

/// The first declared field of the dataset is `f1`. The others follow in the
/// order in which the manifest and then the program define them.
impl fmt::Display for FieldId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "f{}", self.0 + 1)
    }
}

impl Serialize for FieldId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldDef {
    pub name: String,
    /// The type where the field is created. A later filter can make the field
    /// non-null, so use the type of the reference or the output instead.
    pub ty: ValueType,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub dataset: String,
    /// The dataset name in the source.
    pub source_span: Span,
    /// The declared fields of the dataset in the order of the manifest.
    pub scan: Vec<FieldId>,
    pub stages: Vec<Stage>,
    /// The fields of the result in order.
    pub output: Vec<OutputField>,
    fields: Vec<FieldDef>,
}

impl Program {
    /// `id` must come from this program.
    pub fn field(&self, id: FieldId) -> &FieldDef {
        &self.fields[id.0]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputField {
    pub field: FieldId,
    pub ty: ValueType,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stage {
    pub operation: Operation,
    pub span: Span,
}

/// Each operation holds only what it changes, because a full schema for each
/// stage would take quadratic space.
#[derive(Clone, Debug, PartialEq)]
pub enum Operation {
    Filter {
        /// A Bool that may be null. Only true keeps the row.
        predicate: Expr,
        /// The nullable fields that are non-null after this stage.
        refined: Vec<FieldId>,
    },
    /// Adds `field` after the existing ones.
    Derive {
        field: FieldId,
        value: Expr,
    },
    SpatialJoin {
        field: FieldId,
        position: FieldId,
        predicate: crate::spatial::Predicate,
        zones_3857: crate::spatial::ZoneSource,
    },
    /// Keeps these fields in this order.
    Select(Vec<FieldId>),
    /// The output holds the keys and then the aggregates.
    Summarize {
        keys: Vec<FieldId>,
        aggregates: Vec<Aggregate>,
    },
    Sort(Vec<SortKey>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Aggregate {
    pub field: FieldId,
    /// A call of an aggregate builtin.
    pub value: Expr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortKey {
    pub field: FieldId,
    pub direction: SortDirection,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub ty: ValueType,
    pub span: Span,
}

impl Expr {
    /// The checked latitude of a directly nested point. Fields stay dynamic.
    pub(crate) fn literal_latitude(&self) -> Option<(f64, Span)> {
        let ExprKind::Call {
            function: BuiltinId::Point,
            args,
        } = &self.kind
        else {
            return None;
        };
        let lat = &args[1];
        let degrees = match lat.kind {
            ExprKind::Float(value) => value,
            ExprKind::Integer(value) => value as f64,
            _ => return None,
        };
        Some((degrees, lat.span))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExprKind {
    Bool(bool),
    Integer(i64),
    Float(f64),
    Str(String),
    Field(FieldId),
    Call {
        function: BuiltinId,
        /// One for each parameter, in the order of the registry.
        args: Vec<Expr>,
    },
    Neg(Box<Expr>),
    Not(Box<Expr>),
    /// Both sides have the same type.
    Compare {
        left: Box<Expr>,
        op: CompareOp,
        right: Box<Expr>,
    },
    And(Vec<Expr>),
    Or(Vec<Expr>),
    /// Applies each operator in turn from left to right, whatever its
    /// precedence. All operands have the type of the result.
    Arithmetic {
        first: Box<Expr>,
        rest: Vec<(ArithmeticOp, Expr)>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ArithmeticOp {
    Add,
    Sub,
    Mul,
    /// Float64 only.
    Div,
}
