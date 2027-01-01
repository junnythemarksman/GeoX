//! The syntax tree of spec/grammar.ebnf, section 2.
//!
//! A tree holds only what the source says, without names or types resolved.
//! Every span runs from the first to the last token of its node.
//!
//! Operator chains are flat lists, so only parentheses add unbounded depth and
//! the parser limits those. An expression is at most about 1,100 nodes deep.
//! Code that walks a tree, including the derived traits, may therefore recurse.

use serde::Serialize;

use crate::diagnostics::Span;

#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    /// The dataset after `from`.
    pub source: Ident,
    pub stages: Vec<Stage>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ident {
    pub name: String,
    pub span: Span,
}

/// One operation. The span leaves out the `|>` before it.
#[derive(Clone, Debug, PartialEq)]
pub struct Stage {
    pub operation: Operation,
    pub span: Span,
}

/// The parser never produces an empty list here.
#[derive(Clone, Debug, PartialEq)]
pub enum Operation {
    Filter(Expr),
    Derive(Assignment),
    SpatialJoin(Assignment),
    Select(Vec<Ident>),
    Summarize {
        aggregates: Vec<Assignment>,
        by: Vec<Ident>,
    },
    Sort(Vec<SortKey>),
}

/// `name = value`
#[derive(Clone, Debug, PartialEq)]
pub struct Assignment {
    pub name: Ident,
    pub value: Expr,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SortKey {
    pub field: Ident,
    /// `None` when the source names no direction.
    pub direction: Option<SortDirection>,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SortDirection {
    Asc,
    Desc,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExprKind {
    Integer(i64),
    Float(f64),
    Str(String),
    Bool(bool),
    Field(String),
    /// Boxed to keep `Expr` small, since the parser holds many on the stack.
    Call(Box<Call>),
    /// An expression in parentheses. The span of this node includes them and
    /// the span of the inner expression does not.
    Group(Box<Expr>),
    Neg(Box<Expr>),
    Not(Box<Expr>),
    Compare {
        left: Box<Expr>,
        op: CompareOp,
        right: Box<Expr>,
    },
    /// Two or more operands joined by operators of one precedence level. The
    /// operators group to the left, so `a - b - c` means `(a - b) - c`.
    Chain {
        first: Box<Expr>,
        /// Never empty.
        rest: Vec<(ChainOp, Expr)>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub function: Ident,
    /// All positional arguments come before the named ones.
    pub positional: Vec<Expr>,
    /// In source order, with no name twice.
    pub named: Vec<NamedArg>,
}

/// `name: value`
#[derive(Clone, Debug, PartialEq)]
pub struct NamedArg {
    pub name: Ident,
    pub value: Expr,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CompareOp {
    Eq,
    NotEq,
    Lt,
    LtEq,
    Gt,
    GtEq,
}

/// One [`ExprKind::Chain`] holds only `Or`, only `And`, a mix of `Add` and
/// `Sub`, or a mix of `Mul` and `Div`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChainOp {
    Or,
    And,
    Add,
    Sub,
    Mul,
    Div,
}
