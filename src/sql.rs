//! Turns the logical IR into the SQL of a [`Query`].

use crate::diagnostics::Span;
use crate::ir::{Ir, Unspecified};
use crate::job::Query;

/// A node whose behavior the language does not define, so it is not run.
#[derive(Debug, PartialEq, Eq)]
pub struct Refusal {
    pub span: Span,
    pub unspecified: Vec<Unspecified>,
}

/// # Errors
///
/// Returns the first node, in pipeline order, that lists anything unspecified.
pub fn compile(ir: &Ir) -> Result<Query, Refusal> {
    let _ = ir;
    todo!("SQL generation")
}
