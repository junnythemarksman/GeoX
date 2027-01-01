//! The logical IR: the typed operations of one program in execution order. It
//! is described in spec/plan.md, and spec/schemas/ir-v4.json gives its JSON
//! form, which is what the types here serialize to.
//!
//! The IR states what a program means and nothing about how a backend runs it.
//! Where the language leaves a result open, a node lists it as [`Unspecified`].

mod hash;
mod lower;

use std::fmt;

use serde::{Serialize, Serializer};

use crate::diagnostics::Span;
use crate::manifest::Format;
use crate::semantics::{ArithmeticOp, CompareOp, FieldId, SortDirection, Type};

pub use lower::{lower, MAX_OUTPUT_SIZE};

/// Version of the JSON form and of the semantic hash. Any change to either one
/// needs a new version.
pub const IR_VERSION: u32 = 4;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Ir {
    pub ir_version: u32,
    pub language: &'static str,
    /// The node that produces the result, which is the last one.
    pub root: NodeId,
    /// Each node comes after its input. The first one is the only scan.
    pub nodes: Vec<Node>,
}

/// The position of a node, written `n1` for the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeId(usize);

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "n{}", self.0 + 1)
    }
}

impl Serialize for NodeId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Node {
    pub id: NodeId,
    /// `None` for a scan.
    pub input: Option<NodeId>,
    #[serde(flatten)]
    pub operation: Operation,
    /// The fields after this node, in order and with unique names.
    pub output: Vec<OutputField>,
    pub effects: Vec<Effect>,
    /// In the order of the enum and without repeats.
    pub unspecified: Vec<Unspecified>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Operation {
    /// Reads the declared fields, which are the output of the node.
    Scan {
        dataset: String,
        format: Format,
    },
    /// Keeps the rows where the predicate is true.
    Filter {
        predicate: Expr,
    },
    /// Adds `field` after the existing ones.
    Derive {
        field: FieldRef,
        value: Expr,
    },
    SpatialJoin {
        field: FieldRef,
        position: FieldRef,
        predicate: crate::spatial::Predicate,
        zones_3857: crate::spatial::ZoneSource,
    },
    /// Keeps these fields in this order.
    Select {
        fields: Vec<FieldRef>,
    },
    /// The output holds the keys and then the aggregates.
    Aggregate {
        keys: Vec<FieldRef>,
        aggregates: Vec<Aggregate>,
    },
    Sort {
        keys: Vec<SortKey>,
    },
}

impl Operation {
    /// The value of `op` in the JSON form.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Scan { .. } => "scan",
            Self::Filter { .. } => "filter",
            Self::Derive { .. } => "derive",
            Self::SpatialJoin { .. } => "spatial_join",
            Self::Select { .. } => "select",
            Self::Aggregate { .. } => "aggregate",
            Self::Sort { .. } => "sort",
        }
    }
}

/// A field by its identity in one IR and its name. The ID stays the same in
/// every node. A name can be used again after a node drops its first field.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FieldRef {
    pub id: FieldId,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OutputField {
    #[serde(flatten)]
    pub field: FieldRef,
    #[serde(rename = "type", serialize_with = "display")]
    pub ty: Type,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub geometry: Option<crate::job::GeometryMetadata>,
    pub nullable: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Aggregate {
    pub field: FieldRef,
    /// A call of an aggregate builtin.
    pub value: Expr,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SortKey {
    pub field: FieldRef,
    pub direction: SortDirection,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Expr {
    #[serde(flatten)]
    pub kind: ExprKind,
    #[serde(rename = "type", serialize_with = "display")]
    pub ty: Type,
    pub nullable: bool,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ExprKind {
    Literal {
        value: Literal,
    },
    Field(FieldRef),
    Call {
        /// The operator ID of the registry.
        function: &'static str,
        /// One for each parameter, in the order of the registry.
        args: Vec<Argument>,
    },
    Negate {
        value: Box<Expr>,
    },
    Not {
        value: Box<Expr>,
    },
    /// Both sides have the same type.
    Compare {
        comparison: CompareOp,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    /// At least two operands, none of which is an `And`.
    And {
        operands: Vec<Expr>,
    },
    /// At least two operands, none of which is an `Or`.
    Or {
        operands: Vec<Expr>,
    },
    /// Applies the steps in turn to `first`, whatever their usual precedence.
    /// All values have the type of the result.
    Arithmetic {
        first: Box<Expr>,
        steps: Vec<Step>,
    },
}

/// The type of the expression says which one it is.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Literal {
    Bool(bool),
    Int64(i64),
    /// Always finite.
    Float64(f64),
    String(String),
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Argument {
    pub name: &'static str,
    pub value: Expr,
    /// The bounds on a scalar argument that a run must check.
    pub runtime_range: Option<Range>,
    /// The bounds on the latitude of a geographic point that a run must check.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runtime_latitude_range: Option<Range<f64>>,
}

/// `[min, max]`. NaN and the infinities lie outside.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Range<T = i64> {
    pub min: T,
    pub max: T,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Step {
    pub operator: ArithmeticOp,
    pub value: Expr,
}

/// What a run of the node needs besides its input rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Effect {
    DatasetRead,
    Compute,
}

impl Effect {
    pub fn name(self) -> &'static str {
        match self {
            Self::DatasetRead => "dataset_read",
            Self::Compute => "compute",
        }
    }
}

impl Serialize for Effect {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

/// A point that the language does not define yet and that can change the result
/// of a node. A backend must not settle it silently.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Unspecified {
    /// What an operator returns for a null operand.
    NullOperand,
    /// What happens when an Int64 result does not fit Int64.
    IntegerOverflow,
    /// What Float64 arithmetic does when the result is not finite, which
    /// includes division by zero.
    FloatNonFinite,
    /// How NaN compares, groups and sorts.
    NanComparison,
    /// Which of two String or two Bool values is smaller.
    ValueOrder,
    /// Whether rows with a null key form a group.
    NullGroupKey,
    /// Whether nulls sort first or last.
    NullPlacement,
    /// The order of rows with equal sort keys.
    SortTies,
    /// Whether the rows keep the order of an earlier sort.
    OrderAfterSort,
}

impl Unspecified {
    pub fn name(self) -> &'static str {
        match self {
            Self::NullOperand => "null_operand",
            Self::IntegerOverflow => "integer_overflow",
            Self::FloatNonFinite => "float_non_finite",
            Self::NanComparison => "nan_comparison",
            Self::ValueOrder => "value_order",
            Self::NullGroupKey => "null_group_key",
            Self::NullPlacement => "null_placement",
            Self::SortTies => "sort_ties",
            Self::OrderAfterSort => "order_after_sort",
        }
    }
}

impl Serialize for Unspecified {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.name())
    }
}

fn display<S: Serializer>(ty: &Type, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(ty)
}
