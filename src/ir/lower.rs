//! Builds the IR of a checked program.
//!
//! The typed program already resolves names, constants, argument order and
//! groups. This step adds what each node needs on its own and joins nested
//! `and` and `or`, which mean the same with and without parentheses.
//!
//! Recursion follows the typed expressions, whose depth the parser limits.

use std::collections::{BTreeSet, HashSet};

use serde_json::json;

use super::{
    Aggregate, Argument, Effect, Expr, ExprKind, FieldRef, Ir, Literal, Node, NodeId, Operation,
    OutputField, Range, SortKey, Step, Unspecified, IR_VERSION,
};
use crate::diagnostics::{Code, Diagnostic, Location, Span};
use crate::manifest::{Format, Manifest, LANGUAGE_VERSION};
use crate::registry::{BuiltinId, ParamType, WEB_MERCATOR_MAX_LATITUDE};
use crate::semantics::{self as typed, FieldId, Program, Type};

/// The limit for the output fields of all nodes together. Each one counts as
/// [`FIELD_SIZE`] and the bytes of its name. Without a limit a small program
/// with many stages over a wide schema would need quadratic space.
pub const MAX_OUTPUT_SIZE: usize = 8 * 1024 * 1024;
const FIELD_SIZE: usize = 64;

/// Builds the IR of `program`, which must be checked against `manifest`. It
/// reads no file. `file` is the path that diagnostics name. Takes O(n + s) time
/// and space for a program of size n and output fields of size
/// s <= [`MAX_OUTPUT_SIZE`].
///
/// # Errors
///
/// Returns GX-PLAN-001 alone when the output fields exceed [`MAX_OUTPUT_SIZE`].
///
/// # Panics
///
/// Panics when `manifest` lacks the dataset of `program`.
pub fn lower(program: &Program, manifest: &Manifest, file: &str) -> Result<Ir, Vec<Diagnostic>> {
    let dataset = manifest
        .dataset(&program.dataset)
        .expect("the program is checked against this manifest");
    let mut lowerer = Lowerer {
        program,
        file,
        nodes: Vec::new(),
        row: Vec::new(),
        refined: HashSet::new(),
        output_size: 0,
        unique: None,
        sorted: false,
    };
    lowerer.scan(dataset.format)?;
    for stage in &program.stages {
        lowerer.stage(stage)?;
    }
    Ok(Ir {
        ir_version: IR_VERSION,
        language: LANGUAGE_VERSION,
        root: NodeId(lowerer.nodes.len() - 1),
        nodes: lowerer.nodes,
    })
}

struct Lowerer<'a> {
    program: &'a Program,
    file: &'a str,
    nodes: Vec<Node>,
    /// The fields after the last node.
    row: Vec<FieldId>,
    /// The fields that a filter has made non-null.
    refined: HashSet<FieldId>,
    /// The size of all output fields so far, as [`MAX_OUTPUT_SIZE`] counts it.
    output_size: usize,
    /// Fields that together differ between any two rows, if some are known.
    unique: Option<HashSet<FieldId>>,
    /// True after a sort, until an aggregate.
    sorted: bool,
}

impl Lowerer<'_> {
    fn scan(&mut self, format: Format) -> Result<(), Vec<Diagnostic>> {
        self.row.clone_from(&self.program.scan);
        let scan = Operation::Scan {
            dataset: self.program.dataset.clone(),
            format,
        };
        let span = self.program.source_span;
        self.node(scan, Effect::DatasetRead, BTreeSet::new(), span)
    }

    fn stage(&mut self, stage: &typed::Stage) -> Result<(), Vec<Diagnostic>> {
        let mut open = BTreeSet::new();
        let operation = match &stage.operation {
            typed::Operation::Filter { predicate, refined } => {
                self.refined.extend(refined);
                Operation::Filter {
                    predicate: expression(self.program, predicate, &mut open),
                }
            }
            typed::Operation::Derive { field, value } => {
                self.row.push(*field);
                Operation::Derive {
                    field: self.field(*field),
                    value: expression(self.program, value, &mut open),
                }
            }
            typed::Operation::SpatialJoin {
                field,
                position,
                predicate,
                zones_3857,
            } => {
                self.unique = None;
                self.row.push(*field);
                Operation::SpatialJoin {
                    field: self.field(*field),
                    position: self.field(*position),
                    predicate: *predicate,
                    zones_3857: zones_3857.clone(),
                }
            }
            typed::Operation::Select(fields) => {
                self.row.clone_from(fields);
                Operation::Select {
                    fields: fields.iter().map(|field| self.field(*field)).collect(),
                }
            }
            typed::Operation::Summarize { keys, aggregates } => {
                self.aggregate(keys, aggregates, &mut open)
            }
            typed::Operation::Sort(keys) => self.sort(keys, &mut open),
        };
        match operation {
            Operation::Aggregate { .. } => self.sorted = false,
            Operation::Sort { .. } => self.sorted = true,
            _ if self.sorted => {
                open.insert(Unspecified::OrderAfterSort);
            }
            _ => {}
        }
        self.node(operation, Effect::Compute, open, stage.span)
    }

    fn aggregate(
        &mut self,
        keys: &[FieldId],
        aggregates: &[typed::Aggregate],
        open: &mut BTreeSet<Unspecified>,
    ) -> Operation {
        for key in keys {
            let key = self.output(*key);
            if key.nullable {
                open.insert(Unspecified::NullGroupKey);
            }
            if key.ty == Type::Float64 {
                open.insert(Unspecified::NanComparison);
            }
        }
        // Open grouping rules could give two groups the same key.
        self.unique = open.is_empty().then(|| keys.iter().copied().collect());
        self.row = keys.to_vec();
        self.row.extend(aggregates.iter().map(|a| a.field));
        Operation::Aggregate {
            keys: keys.iter().map(|key| self.field(*key)).collect(),
            aggregates: aggregates
                .iter()
                .map(|aggregate| Aggregate {
                    field: self.field(aggregate.field),
                    value: expression(self.program, &aggregate.value, open),
                })
                .collect(),
        }
    }

    fn sort(&mut self, keys: &[typed::SortKey], open: &mut BTreeSet<Unspecified>) -> Operation {
        // The checker requires distinct, visible keys. If they cover the
        // whole row and equal keys have identical representations, even a
        // preview ending inside a run of duplicates has a unique prefix.
        let mut whole_row = keys.len() == self.row.len();
        for key in keys {
            let key = self.output(key.field);
            if key.nullable {
                open.insert(Unspecified::NullPlacement);
            }
            if key.ty == Type::Float64 {
                open.insert(Unspecified::NanComparison);
            }
            whole_row &= !key.nullable
                && matches!(
                    key.ty,
                    Type::Bool | Type::Int64 | Type::String | Type::Timestamp | Type::H3Cell(_)
                );
        }
        let covers_group = self.unique.as_ref().is_some_and(|group| {
            let sorted: HashSet<_> = keys.iter().map(|key| key.field).collect();
            group.is_subset(&sorted)
        });
        if !whole_row && !covers_group {
            open.insert(Unspecified::SortTies);
        }
        Operation::Sort {
            keys: keys
                .iter()
                .map(|key| SortKey {
                    field: self.field(key.field),
                    direction: key.direction,
                })
                .collect(),
        }
    }

    fn field(&self, id: FieldId) -> FieldRef {
        field(self.program, id)
    }

    /// The field with its type after the filters so far.
    fn output(&self, id: FieldId) -> OutputField {
        let ty = self.program.field(id).ty;
        OutputField {
            field: self.field(id),
            ty: ty.ty,
            geometry: crate::job::ColumnType::from_type(ty.ty)
                .and_then(crate::job::ColumnType::geometry),
            nullable: ty.nullable && !self.refined.contains(&id),
        }
    }

    /// Adds a node whose output is the current row.
    fn node(
        &mut self,
        operation: Operation,
        effect: Effect,
        unspecified: BTreeSet<Unspecified>,
        span: Span,
    ) -> Result<(), Vec<Diagnostic>> {
        let names = self.row.iter().map(|id| &self.program.field(*id).name);
        self.output_size += names.map(|name| name.len() + FIELD_SIZE).sum::<usize>();
        if self.output_size > MAX_OUTPUT_SIZE {
            return Err(vec![self.too_large(span)]);
        }
        let index = self.nodes.len();
        let effects = if matches!(
            operation,
            Operation::SpatialJoin {
                zones_3857: crate::spatial::ZoneSource::Dataset(_),
                ..
            }
        ) {
            vec![Effect::DatasetRead, Effect::Compute]
        } else {
            vec![effect]
        };
        self.nodes.push(Node {
            id: NodeId(index),
            input: index.checked_sub(1).map(NodeId),
            operation,
            output: self.row.iter().map(|id| self.output(*id)).collect(),
            effects,
            unspecified: unspecified.into_iter().collect(),
            span,
        });
        Ok(())
    }

    fn too_large(&self, span: Span) -> Diagnostic {
        Diagnostic {
            span: Some(Location {
                file: self.file.to_owned(),
                span,
            }),
            expected: Some(json!({ "max_size": MAX_OUTPUT_SIZE })),
            actual: Some(json!({"stages": self.program.stages.len(), "fields": self.row.len()})),
            hint: Some("Use fewer stages, or select fewer fields in an early stage.".into()),
            ..Diagnostic::error(
                Code::PlanTooLarge,
                "The output fields of all stages up to this one are too large to list.",
            )
        }
    }
}

fn field(program: &Program, id: FieldId) -> FieldRef {
    FieldRef {
        id,
        name: program.field(id).name.clone(),
    }
}

/// Converts an expression and adds to `open` what it leaves unspecified.
fn expression(program: &Program, expr: &typed::Expr, open: &mut BTreeSet<Unspecified>) -> Expr {
    note_unspecified(expr, open);
    let mut boxed = |inner: &typed::Expr| Box::new(expression(program, inner, open));
    let kind = match &expr.kind {
        typed::ExprKind::Bool(value) => literal(Literal::Bool(*value)),
        typed::ExprKind::Integer(value) => literal(Literal::Int64(*value)),
        typed::ExprKind::Float(value) => literal(Literal::Float64(*value)),
        typed::ExprKind::Str(value) => literal(Literal::String(value.clone())),
        typed::ExprKind::Field(id) => ExprKind::Field(field(program, *id)),
        typed::ExprKind::Call { function, args } => call(program, *function, args, open),
        typed::ExprKind::Neg(value) => ExprKind::Negate {
            value: boxed(value),
        },
        typed::ExprKind::Not(value) => ExprKind::Not {
            value: boxed(value),
        },
        typed::ExprKind::Compare { left, op, right } => ExprKind::Compare {
            comparison: *op,
            left: boxed(left),
            right: boxed(right),
        },
        typed::ExprKind::And(_) => ExprKind::And {
            operands: joined(program, expr, open),
        },
        typed::ExprKind::Or(_) => ExprKind::Or {
            operands: joined(program, expr, open),
        },
        typed::ExprKind::Arithmetic { first, rest } => ExprKind::Arithmetic {
            first: boxed(first),
            steps: steps(program, rest, open),
        },
    };
    Expr {
        kind,
        ty: expr.ty.ty,
        nullable: expr.ty.nullable,
        span: expr.span,
    }
}

fn literal(value: Literal) -> ExprKind {
    ExprKind::Literal { value }
}

/// The operands of an `And` or `Or`, with those of nested nodes of the same
/// kind in their place. Both operators are associative, also with nulls.
fn joined(program: &Program, expr: &typed::Expr, open: &mut BTreeSet<Unspecified>) -> Vec<Expr> {
    let is_and = matches!(expr.kind, typed::ExprKind::And(_));
    let mut operands = Vec::new();
    // The next expression is on top. A loop keeps the stack flat.
    let mut pending = vec![expr];
    while let Some(expr) = pending.pop() {
        match &expr.kind {
            typed::ExprKind::And(nested) if is_and => pending.extend(nested.iter().rev()),
            typed::ExprKind::Or(nested) if !is_and => pending.extend(nested.iter().rev()),
            _ => operands.push(expression(program, expr, open)),
        }
    }
    operands
}

fn steps(
    program: &Program,
    rest: &[(typed::ArithmeticOp, typed::Expr)],
    open: &mut BTreeSet<Unspecified>,
) -> Vec<Step> {
    rest.iter()
        .map(|(operator, value)| Step {
            operator: *operator,
            value: expression(program, value, open),
        })
        .collect()
}

fn call(
    program: &Program,
    function: BuiltinId,
    args: &[typed::Expr],
    open: &mut BTreeSet<Unspecified>,
) -> ExprKind {
    let builtin = function.builtin();
    let args = builtin.params.iter().zip(args).map(|(param, value)| {
        // The type checker has already checked every constant.
        let constant = matches!(
            value.kind,
            typed::ExprKind::Integer(_) | typed::ExprKind::Float(_)
        );
        let runtime_range = match param.accepts {
            ParamType::Degrees { max } if !constant => Some(Range {
                min: -i64::from(max),
                max: i64::from(max),
            }),
            _ => None,
        };
        Argument {
            name: param.name,
            value: expression(program, value, open),
            runtime_range,
            runtime_latitude_range: (function == BuiltinId::WebMercator
                && value.literal_latitude().is_none())
            .then_some(Range {
                min: -WEB_MERCATOR_MAX_LATITUDE,
                max: WEB_MERCATOR_MAX_LATITUDE,
            }),
        }
    });
    ExprKind::Call {
        function: builtin.operator_id,
        args: args.collect(),
    }
}

/// Looks at the operator of `expr` and not at its operands.
fn note_unspecified(expr: &typed::Expr, open: &mut BTreeSet<Unspecified>) {
    let is_field = matches!(expr.kind, typed::ExprKind::Field(_));
    if expr.ty.nullable && !is_field {
        open.insert(Unspecified::NullOperand);
    }
    match &expr.kind {
        typed::ExprKind::Neg(_) | typed::ExprKind::Arithmetic { .. }
            if expr.ty.ty == Type::Int64 =>
        {
            open.insert(Unspecified::IntegerOverflow);
        }
        typed::ExprKind::Arithmetic { .. } => {
            open.insert(Unspecified::FloatNonFinite);
        }
        _ => {}
    }
}
