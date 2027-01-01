//! The binder and type checker. One pass over the stages keeps the current row
//! schema and resolves each name against it.
//!
//! A `None` for an expression or a field type means that an error behind it is
//! already reported. Whatever uses it stays silent, which prevents cascades.
//!
//! Recursion follows the syntax tree, whose depth the parser limits. Methods on
//! the recursive path leave each report to another method, because the values of
//! a report would enlarge every stack frame of an unoptimized build. The pass
//! takes expected O(n) time and space for n syntax nodes and declared fields.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};

use super::{
    Aggregate, ArithmeticOp, Expr, ExprKind, FieldDef, FieldId, Operation, OutputField, Program,
    SortKey, Stage, Type, ValueType,
};
use crate::diagnostics::{Code, Diagnostic, Location, Span};
use crate::manifest::Manifest;
use crate::registry::{
    lookup, Builtin, BuiltinId, ParamType, ReturnType, BUILTINS, WEB_MERCATOR_MAX_LATITUDE,
};
use crate::syntax::ast::{self, ChainOp, CompareOp, Ident, SortDirection};

/// A diagnostic lists at most this many names, each at most this many bytes
/// long. Many errors against a large schema then stay small.
const MAX_LISTED_NAMES: usize = 20;
const MAX_LISTED_NAME_BYTES: usize = 64;

const NUMERIC: &[&str] = &["Int64", "Float64"];

/// The types with equality and an order.
const COMPARABLE: &[&str] = &[
    "Bool",
    "Int64",
    "Float64",
    "String",
    "Timestamp<UTC,ms>",
    "H3Cell",
    "Area<m²>",
    "ProjectedArea<m²>",
    "SphericalArea<m²>",
    "ProjectedDistance<m>",
    "SphericalDistance<m>",
];

/// Binds `program` to the manifest and checks its types. It reads no file.
/// `file` is the path that diagnostics name.
///
/// # Errors
///
/// Returns every independent error, ordered by start offset.
pub fn check(
    program: &ast::Program,
    manifest: &Manifest,
    file: &str,
) -> Result<Program, Vec<Diagnostic>> {
    let mut checker = Checker {
        file,
        fields: Vec::new(),
        row: Row::default(),
        join_allowed: true,
        manifest,
        diagnostics: Vec::new(),
    };
    let scan = checker.source(&program.source, manifest);
    // Every stage is checked before the first `None` counts.
    let stages: Vec<Option<Stage>> = program.stages.iter().map(|s| checker.stage(s)).collect();
    let stages: Option<Vec<Stage>> = stages.into_iter().collect();
    let columns = checker.row.columns.iter();
    let output: Option<Vec<OutputField>> = columns
        .map(|column| column.field.map(|(field, ty)| OutputField { field, ty }))
        .collect();
    let mut diagnostics = checker.diagnostics;
    match (stages, output) {
        (Some(stages), Some(output)) if diagnostics.is_empty() => Ok(Program {
            dataset: program.source.name.clone(),
            source_span: program.source.span,
            scan,
            stages,
            output,
            fields: checker.fields,
        }),
        _ => {
            debug_assert!(!diagnostics.is_empty(), "a failure without a report");
            diagnostics.sort_by_key(|d| d.span.as_ref().map(|location| location.span.start()));
            Err(diagnostics)
        }
    }
}

type Bound = Option<(FieldId, ValueType)>;

struct Column<'a> {
    name: &'a str,
    field: Bound,
}

/// The fields at one point of the pipeline, in order and with unique names.
#[derive(Default)]
struct Row<'a> {
    columns: Vec<Column<'a>>,
    index: HashMap<&'a str, usize>,
    /// True after an unknown dataset, where any other field might exist.
    open: bool,
}

struct Checker<'a> {
    file: &'a str,
    fields: Vec<FieldDef>,
    row: Row<'a>,
    join_allowed: bool,
    manifest: &'a Manifest,
    diagnostics: Vec<Diagnostic>,
}

impl<'a> Checker<'a> {
    fn report(
        &mut self,
        code: Code,
        span: Span,
        message: String,
        expected: Value,
        actual: Value,
        hint: Option<String>,
    ) {
        self.diagnostics.push(Diagnostic {
            span: Some(Location {
                file: self.file.to_owned(),
                span,
            }),
            expected: Some(expected),
            actual: Some(actual),
            hint,
            ..Diagnostic::error(code, message)
        });
    }

    /// Reports a value whose type is not in `expected`.
    fn wrong_type(&mut self, span: Span, what: &str, expected: &[&str], actual: ValueType) {
        let accepted = expected.join(" or ");
        self.report(
            Code::TypeMismatch,
            span,
            format!("{what} must have the type {accepted} and not {actual}."),
            json!({ "types": expected }),
            json!({"type": actual.to_string()}),
            None,
        );
    }

    // Fields.

    fn new_field(&mut self, name: &str, ty: ValueType) -> (FieldId, ValueType) {
        self.fields.push(FieldDef {
            name: name.to_owned(),
            ty,
        });
        (FieldId(self.fields.len() - 1), ty)
    }

    /// The field that `name` refers to in the current row.
    fn resolve(&mut self, name: &str, span: Span) -> Bound {
        if let Some(&index) = self.row.index.get(name) {
            return self.row.columns[index].field;
        }
        if !self.row.open {
            let expected = names("fields", self.row.columns.iter().map(|column| column.name));
            self.report(
                Code::BindUnknownField,
                span,
                format!("There is no field `{name}` at this stage."),
                expected,
                json!({ "field": name }),
                None,
            );
        }
        None
    }

    /// Adds a column to `row`. A name that is taken leaves the type of the
    /// column open, since either meaning could be the intended one.
    fn add_column(&mut self, row: &mut Row<'a>, name: &'a Ident, field: Bound) {
        if let Some(&index) = row.index.get(name.name.as_str()) {
            self.repeated(name);
            row.columns[index].field = None;
            return;
        }
        row.index.insert(&name.name, row.columns.len());
        row.columns.push(Column {
            name: &name.name,
            field,
        });
    }

    fn repeated(&mut self, name: &Ident) {
        self.report(
            Code::BindRepeatedField,
            name.span,
            format!("The field name `{}` is already used here.", name.name),
            json!({"unique": true}),
            json!({"field": name.name}),
            None,
        );
    }

    // Program and operations.

    fn source(&mut self, source: &'a Ident, manifest: &'a Manifest) -> Vec<FieldId> {
        let Some(dataset) = manifest.dataset(&source.name) else {
            self.row.open = true;
            let datasets = manifest.datasets.iter().map(|d| d.name.as_str());
            self.report(
                Code::BindUnknownDataset,
                source.span,
                format!("The manifest declares no dataset `{}`.", source.name),
                names("datasets", datasets),
                json!({"dataset": source.name}),
                None,
            );
            return Vec::new();
        };
        let mut scan = Vec::new();
        for declared in &dataset.schema {
            let ty = ValueType {
                ty: declared.scalar.into(),
                nullable: declared.nullable,
            };
            let field = self.new_field(&declared.name, ty);
            // The manifest guarantees unique names.
            let index = self.row.columns.len();
            self.row.index.insert(&declared.name, index);
            self.row.columns.push(Column {
                name: &declared.name,
                field: Some(field),
            });
            scan.push(field.0);
        }
        scan
    }

    fn stage(&mut self, stage: &'a ast::Stage) -> Option<Stage> {
        let operation = match &stage.operation {
            ast::Operation::Filter(predicate) => self.filter(predicate),
            ast::Operation::Derive(assignment) => self.derive(assignment),
            ast::Operation::SpatialJoin(assignment) => self.spatial_join(assignment),
            ast::Operation::Select(names) => self.select(names),
            ast::Operation::Summarize { aggregates, by } => {
                self.join_allowed = false;
                self.summarize(aggregates, by)
            }
            ast::Operation::Sort(keys) => self.sort(keys),
        }?;
        Some(Stage {
            operation,
            span: stage.span,
        })
    }

    fn filter(&mut self, predicate: &ast::Expr) -> Option<Operation> {
        let checked = self.bool(predicate, "A filter");
        // This reads the syntax, so an error elsewhere in the predicate does
        // not make its fields look nullable later.
        let mut refined = Vec::new();
        self.refine(predicate, &mut refined);
        Some(Operation::Filter {
            predicate: checked?,
            refined,
        })
    }

    /// Makes `x` non-null for each `is_present(x)` that must be true for the
    /// row to pass. A call with an unknown name counts too, because it may be a
    /// misspelling. That accepts nothing, since the call is an error.
    fn refine(&mut self, predicate: &ast::Expr, refined: &mut Vec<FieldId>) {
        match &predicate.kind {
            ast::ExprKind::Group(inner) => self.refine(inner, refined),
            ast::ExprKind::Chain { first, rest } if rest[0].0 == ChainOp::And => {
                self.refine(first, refined);
                for (_, operand) in rest {
                    self.refine(operand, refined);
                }
            }
            ast::ExprKind::Call(call)
                if lookup(&call.function.name).is_none_or(|b| b.id == BuiltinId::IsPresent) =>
            {
                let named = call.named.iter().map(|argument| &argument.value);
                for argument in call.positional.iter().chain(named) {
                    let ast::ExprKind::Field(name) = &ungroup(argument).kind else {
                        continue;
                    };
                    let Some(&index) = self.row.index.get(name.as_str()) else {
                        continue;
                    };
                    if let Some((field, ty)) = &mut self.row.columns[index].field {
                        if ty.nullable {
                            ty.nullable = false;
                            refined.push(*field);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn derive(&mut self, assignment: &'a ast::Assignment) -> Option<Operation> {
        let value = self.expr(&assignment.value);
        let ty = value.as_ref().map(|value| value.ty);
        let field = ty.map(|ty| self.new_field(&assignment.name.name, ty));
        let mut row = std::mem::take(&mut self.row);
        self.add_column(&mut row, &assignment.name, field);
        self.row = row;
        Some(Operation::Derive {
            field: field?.0,
            value: value?,
        })
    }

    fn spatial_join(&mut self, assignment: &'a ast::Assignment) -> Option<Operation> {
        let parsed = if self.join_allowed {
            parse_join(ungroup(&assignment.value))
        } else {
            Err("Only one spatial join is supported and it must precede any summarize.")
        };
        self.join_allowed = false;
        let (name, span, predicate, source) = match parsed {
            Ok(join) => join,
            Err(message) => {
                self.report(Code::TypeMismatch, assignment.value.span, message.to_owned(),
                    json!({"predicate": ["within(position, zones_3857(...))", "covers(zones_3857(...), position)"]}),
                    json!({"stage": "spatial_join"}), None);
                return None;
            }
        };
        use crate::spatial::{ZoneDataset, ZoneSource};
        let zones_3857 = match source {
            ParsedZones::Inline(areas) => ZoneSource::Inline(areas),
            ParsedZones::Dataset(dataset, at) => {
                let Some(found) = self.manifest.dataset(dataset) else {
                    self.report(
                        Code::BindUnknownDataset,
                        at,
                        format!("The manifest declares no dataset `{dataset}`."),
                        names(
                            "datasets",
                            self.manifest.datasets.iter().map(|d| d.name.as_str()),
                        ),
                        json!({"dataset":dataset}),
                        None,
                    );
                    return None;
                };
                let Some(input) = ZoneDataset::from_manifest(found) else {
                    self.report(Code::TypeMismatch, at,
                        "A zones_3857 dataset requires CSV with two non-null String fields named label and coordinates.".into(),
                        json!({"format":"csv","label":"String","coordinates":"String"}),
                        json!({"dataset":dataset}), None);
                    return None;
                };
                ZoneSource::Dataset(Box::new(input))
            }
        };
        let (position, ty) = self.resolve(name, span)?;
        if ty.ty != Type::WebMercator || ty.nullable {
            self.wrong_type(span, "A join position", &["Point<EPSG:3857>"], ty);
            return None;
        }
        let field = self.new_field(
            &assignment.name.name,
            ValueType {
                ty: Type::String,
                nullable: false,
            },
        );
        let mut row = std::mem::take(&mut self.row);
        self.add_column(&mut row, &assignment.name, Some(field));
        self.row = row;
        Some(Operation::SpatialJoin {
            field: field.0,
            position,
            predicate,
            zones_3857,
        })
    }

    fn select(&mut self, names: &'a [Ident]) -> Option<Operation> {
        let mut row = Row::default();
        let fields = self.keep(&mut row, names);
        self.row = row;
        let fields = fields.into_iter().map(|field| Some(field?.0));
        Some(Operation::Select(fields.collect::<Option<_>>()?))
    }

    /// Copies the named columns of the current row to `row`.
    fn keep(&mut self, row: &mut Row<'a>, names: &'a [Ident]) -> Vec<Bound> {
        let mut kept = Vec::new();
        for name in names {
            // The second use of an unknown name is only reported as repeated.
            let repeated = row.index.contains_key(name.name.as_str());
            let field = if repeated {
                None
            } else {
                self.resolve(&name.name, name.span)
            };
            self.add_column(row, name, field);
            kept.push(field);
        }
        kept
    }

    fn summarize(
        &mut self,
        aggregates: &'a [ast::Assignment],
        by: &'a [Ident],
    ) -> Option<Operation> {
        let mut row = Row::default();
        let keys = self.keep(&mut row, by);
        for (name, field) in by.iter().zip(&keys) {
            self.key(name, *field, "A `by` field");
        }
        let mut checked = Vec::new();
        for assignment in aggregates {
            let value = self.aggregate(&assignment.value);
            let ty = value.as_ref().map(|value| value.ty);
            let field = ty.map(|ty| self.new_field(&assignment.name.name, ty));
            self.add_column(&mut row, &assignment.name, field);
            let pair = field.zip(value);
            checked.push(pair.map(|((field, _), value)| Aggregate { field, value }));
        }
        self.row = row;
        let keys = keys.into_iter().map(|field| Some(field?.0));
        Some(Operation::Summarize {
            keys: keys.collect::<Option<_>>()?,
            aggregates: checked.into_iter().collect::<Option<_>>()?,
        })
    }

    /// The value of a `summarize` field, which is one call of an aggregate.
    fn aggregate(&mut self, value: &ast::Expr) -> Option<Expr> {
        let value = ungroup(value);
        if let ast::ExprKind::Call(call) = &value.kind {
            // An unknown function might be meant as an aggregate.
            if lookup(&call.function.name).is_none_or(|builtin| builtin.aggregate) {
                return self.call(call, value.span, true);
            }
        }
        let aggregates: Vec<&str> = BUILTINS
            .iter()
            .filter(|builtin| builtin.aggregate)
            .map(|builtin| builtin.name)
            .collect();
        self.report(
            Code::TypeNotAggregate,
            value.span,
            "A `summarize` value must be a single call of an aggregate function.".into(),
            names("functions", aggregates.into_iter()),
            json!({"aggregate": false}),
            None,
        );
        None
    }

    fn sort(&mut self, keys: &'a [ast::SortKey]) -> Option<Operation> {
        let mut seen = HashSet::new();
        let mut checked = Vec::new();
        for key in keys {
            if !seen.insert(key.field.name.as_str()) {
                self.repeated(&key.field);
                continue;
            }
            let field = self.resolve(&key.field.name, key.field.span);
            self.key(&key.field, field, "A sort key");
            checked.push(field.map(|(field, _)| SortKey {
                field,
                direction: key.direction.unwrap_or(SortDirection::Asc),
            }));
        }
        Some(Operation::Sort(checked.into_iter().collect::<Option<_>>()?))
    }

    /// Reports a group or sort key whose type has no equality or order.
    fn key(&mut self, name: &Ident, field: Bound, what: &str) {
        if let Some((_, ty)) = field.filter(|(_, ty)| ty.ty.is_geometry()) {
            self.wrong_type(name.span, what, COMPARABLE, ty);
        }
    }

    // Expressions.

    fn expr(&mut self, expr: &ast::Expr) -> Option<Expr> {
        let span = expr.span;
        match &expr.kind {
            ast::ExprKind::Call(call) => self.call(call, span, false),
            ast::ExprKind::Group(inner) => self.expr(inner),
            ast::ExprKind::Neg(inner) => self.negate(inner, span),
            ast::ExprKind::Not(inner) => self.not(inner, span),
            ast::ExprKind::Compare { left, op, right } => self.compare(left, *op, right, span),
            ast::ExprKind::Chain { first, rest } => match rest[0].0 {
                ChainOp::And => {
                    self.logical(first, rest, span, "An operand of `and`", ExprKind::And)
                }
                ChainOp::Or => self.logical(first, rest, span, "An operand of `or`", ExprKind::Or),
                _ => self.arithmetic(first, rest),
            },
            _ => self.leaf(expr),
        }
    }

    /// A literal or a field.
    fn leaf(&mut self, expr: &ast::Expr) -> Option<Expr> {
        let span = expr.span;
        let (kind, ty) = match &expr.kind {
            ast::ExprKind::Integer(value) => (ExprKind::Integer(*value), Type::Int64),
            ast::ExprKind::Float(value) => (ExprKind::Float(*value), Type::Float64),
            ast::ExprKind::Str(value) => (ExprKind::Str(value.clone()), Type::String),
            ast::ExprKind::Bool(value) => (ExprKind::Bool(*value), Type::Bool),
            ast::ExprKind::Field(name) => {
                let (field, ty) = self.resolve(name, span)?;
                let kind = ExprKind::Field(field);
                return Some(Expr { kind, ty, span });
            }
            _ => unreachable!("`expr` handles every other kind"),
        };
        let nullable = false;
        Some(Expr {
            kind,
            ty: ValueType { ty, nullable },
            span,
        })
    }

    fn not(&mut self, inner: &ast::Expr, span: Span) -> Option<Expr> {
        let inner = self.bool(inner, "The operand of `not`")?;
        Some(Expr {
            ty: inner.ty,
            kind: ExprKind::Not(Box::new(inner)),
            span,
        })
    }

    fn bool(&mut self, expr: &ast::Expr, what: &str) -> Option<Expr> {
        let checked = self.expr(expr)?;
        if checked.ty.ty != Type::Bool {
            self.wrong_type(checked.span, what, &["Bool"], checked.ty);
            return None;
        }
        Some(checked)
    }

    fn logical(
        &mut self,
        first: &ast::Expr,
        rest: &[(ChainOp, ast::Expr)],
        span: Span,
        what: &str,
        node: fn(Vec<Expr>) -> ExprKind,
    ) -> Option<Expr> {
        let mut operands = vec![self.bool(first, what)];
        for (_, operand) in rest {
            operands.push(self.bool(operand, what));
        }
        let operands: Vec<Expr> = operands.into_iter().collect::<Option<_>>()?;
        Some(Expr {
            ty: ValueType {
                ty: Type::Bool,
                nullable: operands.iter().any(|operand| operand.ty.nullable),
            },
            kind: node(operands),
            span,
        })
    }

    fn compare(
        &mut self,
        left: &ast::Expr,
        op: CompareOp,
        right: &ast::Expr,
        span: Span,
    ) -> Option<Expr> {
        let (left, right) = (self.expr(left), self.expr(right));
        let (left, right) = self.unify(left?, right?, span)?;
        if left.ty.ty.is_geometry() {
            self.wrong_type(span, "An operand of a comparison", COMPARABLE, left.ty);
            return None;
        }
        Some(Expr {
            ty: ValueType {
                ty: Type::Bool,
                nullable: left.ty.nullable || right.ty.nullable,
            },
            kind: ExprKind::Compare {
                left: Box::new(left),
                op,
                right: Box::new(right),
            },
            span,
        })
    }

    /// Gives both operands one type. The only conversion turns an integer
    /// constant into the Float64 with exactly the same value.
    fn unify(&mut self, left: Expr, right: Expr, span: Span) -> Option<(Expr, Expr)> {
        let (left_type, right_type) = (left.ty, right.ty);
        let unified = match (left_type.ty, right_type.ty) {
            (l, r) if l == r => Some((left, right)),
            (Type::Int64, Type::Float64) => exact_float(left).map(|left| (left, right)),
            (Type::Float64, Type::Int64) => exact_float(right).map(|right| (left, right)),
            _ => None,
        };
        if unified.is_none() {
            let numeric = is_numeric(left_type.ty) && is_numeric(right_type.ty);
            self.report(
                Code::TypeMismatch,
                span,
                format!("The operands have the different types {left_type} and {right_type}."),
                json!({"same_type": true}),
                json!({"left": left_type.to_string(), "right": right_type.to_string()}),
                numeric.then(|| {
                    "Only an integer constant that Float64 represents exactly is converted.".into()
                }),
            );
        }
        unified
    }

    fn number(&mut self, expr: &ast::Expr) -> Option<Expr> {
        let checked = self.expr(expr)?;
        if !is_numeric(checked.ty.ty) {
            let what = "An arithmetic operand";
            self.wrong_type(checked.span, what, NUMERIC, checked.ty);
            return None;
        }
        Some(checked)
    }

    fn negate(&mut self, inner: &ast::Expr, span: Span) -> Option<Expr> {
        let inner = self.number(inner)?;
        let ty = inner.ty;
        let kind = match inner.kind {
            ExprKind::Integer(value) => {
                ExprKind::Integer(self.in_int64(value.checked_neg(), span)?)
            }
            ExprKind::Float(value) => ExprKind::Float(-value),
            _ => ExprKind::Neg(Box::new(inner)),
        };
        Some(Expr { kind, ty, span })
    }

    /// Reports the overflow of an integer constant, given as `None`.
    fn in_int64(&mut self, value: Option<i64>, span: Span) -> Option<i64> {
        if value.is_none() {
            self.report(
                Code::TypeIntegerOverflow,
                span,
                "The value of this integer constant does not fit Int64.".into(),
                json!({"type": "integer", "min": i64::MIN, "max": i64::MAX}),
                json!({"overflow": true}),
                None,
            );
        }
        value
    }

    fn arithmetic(&mut self, first: &ast::Expr, rest: &[(ChainOp, ast::Expr)]) -> Option<Expr> {
        let start = first.span.start();
        let mut result = self.number(first);
        for (op, operand) in rest {
            let op = match op {
                ChainOp::Add => ArithmeticOp::Add,
                ChainOp::Sub => ArithmeticOp::Sub,
                ChainOp::Mul => ArithmeticOp::Mul,
                ChainOp::Div => ArithmeticOp::Div,
                ChainOp::And | ChainOp::Or => unreachable!("the parser never mixes these"),
            };
            let right = self.number(operand);
            let span = Span::new(start, operand.span.end());
            result = result
                .zip(right)
                .and_then(|(left, right)| self.apply(left, op, right, span));
        }
        result
    }

    fn apply(&mut self, left: Expr, op: ArithmeticOp, right: Expr, span: Span) -> Option<Expr> {
        let (left, right) = self.unify(left, right, span)?;
        let ty = ValueType {
            ty: left.ty.ty,
            nullable: left.ty.nullable || right.ty.nullable,
        };
        if ty.ty == Type::Int64 && op == ArithmeticOp::Div {
            self.report(
                Code::TypeMismatch,
                span,
                "Division needs Float64 operands, and both are Int64.".into(),
                json!({"types": ["Float64"]}),
                json!({"left": left.ty.to_string(), "right": right.ty.to_string()}),
                Some("An integer constant can be written as a float, such as 2.0.".into()),
            );
            return None;
        }
        let kind = match (left.kind, &right.kind) {
            (ExprKind::Integer(l), ExprKind::Integer(r)) => {
                let value = match op {
                    ArithmeticOp::Add => l.checked_add(*r),
                    ArithmeticOp::Sub => l.checked_sub(*r),
                    ArithmeticOp::Mul => l.checked_mul(*r),
                    ArithmeticOp::Div => unreachable!("rejected above"),
                };
                ExprKind::Integer(self.in_int64(value, span)?)
            }
            // Appending keeps the tree flat for a chain of any length.
            (ExprKind::Arithmetic { first, mut rest }, _) => {
                rest.push((op, right));
                ExprKind::Arithmetic { first, rest }
            }
            (kind, _) => ExprKind::Arithmetic {
                first: Box::new(Expr {
                    kind,
                    ty: left.ty,
                    span: left.span,
                }),
                rest: vec![(op, right)],
            },
        };
        Some(Expr { kind, ty, span })
    }

    // Calls.

    fn call(&mut self, call: &ast::Call, span: Span, aggregate_allowed: bool) -> Option<Expr> {
        let Some(builtin) = lookup(&call.function.name) else {
            self.unknown_function(&call.function);
            let named = call.named.iter().map(|argument| &argument.value);
            for argument in call.positional.iter().chain(named) {
                self.expr(argument);
            }
            return None;
        };
        if builtin.aggregate && !aggregate_allowed {
            self.aggregate_not_allowed(builtin.name, span);
            return None;
        }
        let args = self.arguments(builtin, call, span)?;
        if matches!(
            builtin.id,
            BuiltinId::WebMercator | BuiltinId::InverseWebMercator
        ) {
            self.check_transform_depth(&args[0], span)?;
        }
        let ty = self.return_type(builtin.returns, &args)?;
        Some(Expr {
            kind: ExprKind::Call {
                function: builtin.id,
                args,
            },
            ty: ValueType {
                ty,
                nullable: false,
            },
            span,
        })
    }

    /// Keep the guard and diagnostic off the recursive call-checking stack.
    /// Each consecutive transform duplicates parts of its SQL input; named
    /// derived fields break the chain without changing the numeric steps.
    #[inline(never)]
    fn check_transform_depth(&mut self, first: &Expr, span: Span) -> Option<()> {
        const MAX_NESTED_TRANSFORMS: usize = 4;
        let mut transforms = 1;
        let mut current = first;
        while let ExprKind::Call { function, args } = &current.kind {
            if !matches!(
                function,
                BuiltinId::WebMercator | BuiltinId::InverseWebMercator
            ) {
                break;
            }
            transforms += 1;
            current = &args[0];
        }
        if transforms > MAX_NESTED_TRANSFORMS {
            self.report(
                Code::TypeOutOfRange,
                span,
                format!("At most {MAX_NESTED_TRANSFORMS} point transforms may be nested in one expression."),
                json!({"max_nested_transforms": MAX_NESTED_TRANSFORMS}),
                json!({"nested_transforms": transforms}),
                Some("Assign an intermediate point to a field with `derive`.".into()),
            );
            return None;
        }
        Some(())
    }

    /// Resolve the result after checking the arguments. Keep this off the
    /// recursive stack used while visiting nested calls.
    fn return_type(&mut self, result: ReturnType, args: &[Expr]) -> Option<Type> {
        Some(match result {
            ReturnType::Bool => Type::Bool,
            ReturnType::Timestamp => Type::Timestamp,
            ReturnType::Int64 => Type::Int64,
            ReturnType::Point => Type::Point,
            ReturnType::WebMercator => {
                let max = WEB_MERCATOR_MAX_LATITUDE;
                if let Some((lat, span)) = args[0]
                    .literal_latitude()
                    .filter(|(lat, _)| lat.abs() > max)
                {
                    self.report(
                        Code::TypeOutOfRange,
                        span,
                        format!(
                            "The latitude for `web_mercator` must be from -{max} to {max} degrees."
                        ),
                        json!({"type": "number", "min": -max, "max": max}),
                        json!({"value": lat}),
                        None,
                    );
                    return None;
                }
                Type::WebMercator
            }
            ReturnType::H3Cell => {
                let ExprKind::Integer(resolution @ 0..=15) = args[1].kind else {
                    unreachable!("the registry declares this argument as 0 to 15")
                };
                if let Type::H3Cell(max) = args[0].ty.ty {
                    if resolution > i64::from(max) {
                        self.report(
                            Code::TypeOutOfRange,
                            args[1].span,
                            format!("The resolution for `h3_parent` must be from 0 to {max}."),
                            json!({"type": "integer", "min": 0, "max": max}),
                            json!({"value": resolution}),
                            None,
                        );
                        return None;
                    }
                }
                Type::H3Cell(resolution as u8)
            }
            ReturnType::H3Boundary => Type::H3Boundary,
            ReturnType::Area => Type::Area,
            ReturnType::ProjectedArea => Type::ProjectedArea,
            ReturnType::SphericalArea => Type::SphericalArea,
            ReturnType::ProjectedDistance => Type::ProjectedDistance,
            ReturnType::SphericalDistance => Type::SphericalDistance,
        })
    }

    fn unknown_function(&mut self, name: &Ident) {
        self.report(
            Code::BindUnknownFunction,
            name.span,
            format!("There is no function `{}`.", name.name),
            names("functions", BUILTINS.iter().map(|builtin| builtin.name)),
            json!({"function": name.name}),
            None,
        );
    }

    fn aggregate_not_allowed(&mut self, name: &str, span: Span) {
        self.report(
            Code::TypeAggregateNotAllowed,
            span,
            format!("The aggregate `{name}` is allowed only as a whole `summarize` value."),
            json!({"aggregate": false}),
            json!({"function": name}),
            None,
        );
    }

    /// The arguments in the order of the parameters.
    fn arguments(&mut self, builtin: &Builtin, call: &ast::Call, span: Span) -> Option<Vec<Expr>> {
        let params = builtin.params;
        // The outer `Option` says whether the parameter is given.
        let mut args: Vec<Option<Option<Expr>>> = vec![None; params.len()];
        let mut valid = true;

        for (index, argument) in call.positional.iter().enumerate() {
            if index == params.len() {
                self.too_many_arguments(builtin, call.positional.len(), ungroup(argument).span);
                valid = false;
                break;
            }
            let value = self.expr(argument);
            args[index] = Some(value.and_then(|value| self.accept(builtin, index, value)));
        }
        let mut unknown = false;
        for argument in &call.named {
            let name = &argument.name;
            let index = params.iter().position(|param| param.name == name.name);
            if let Some(index) = index.filter(|&index| args[index].is_none()) {
                let value = self.expr(&argument.value);
                args[index] = Some(value.and_then(|value| self.accept(builtin, index, value)));
                continue;
            }
            valid = false;
            unknown |= index.is_none();
            self.unusable_argument(builtin, name, index.is_some());
            self.expr(&argument.value);
        }
        // An unknown name is probably the missing one misspelled.
        if !unknown {
            self.missing_arguments(builtin, &args, span);
        }
        let args = args.into_iter().map(Option::flatten).collect::<Option<_>>();
        args.filter(|_| valid)
    }

    fn too_many_arguments(&mut self, builtin: &Builtin, given: usize, span: Span) {
        self.report(
            Code::BindTooManyArguments,
            span,
            format!(
                "`{}` does not take this many arguments. Its limit is {}.",
                builtin.name,
                builtin.params.len()
            ),
            parameters(builtin),
            json!({ "positional_arguments": given }),
            None,
        );
    }

    /// Reports a named argument that is unknown or already given by position.
    fn unusable_argument(&mut self, builtin: &Builtin, name: &Ident, given: bool) {
        let (code, message) = if given {
            let message = format!("The argument `{}` is already given by position.", name.name);
            (Code::BindArgumentGivenTwice, message)
        } else {
            let message = format!("`{}` has no argument `{}`.", builtin.name, name.name);
            (Code::BindUnknownArgument, message)
        };
        let actual = json!({"argument": name.name});
        self.report(code, name.span, message, parameters(builtin), actual, None);
    }

    fn missing_arguments(&mut self, builtin: &Builtin, args: &[Option<Option<Expr>>], span: Span) {
        let given = builtin.params.iter().zip(args);
        let missing: Vec<&str> = given
            .filter(|(_, argument)| argument.is_none())
            .map(|(param, _)| param.name)
            .collect();
        if missing.is_empty() {
            return;
        }
        let listed = missing.join("` and `");
        self.report(
            Code::BindMissingArgument,
            span,
            format!("The call of `{}` lacks `{listed}`.", builtin.name),
            parameters(builtin),
            json!({ "missing": missing }),
            None,
        );
    }

    /// Checks the value of one argument. Looks at the type, the constancy, the
    /// nullability and the range in that order and reports the first that fails.
    fn accept(&mut self, builtin: &Builtin, index: usize, value: Expr) -> Option<Expr> {
        let param = builtin.params[index];
        let what = format!("The argument `{}` of `{}`", param.name, builtin.name);
        let (type_fits, types) = match param.accepts {
            ParamType::Any => return Some(value),
            ParamType::Timestamp => (value.ty.ty == Type::Timestamp, &["Timestamp<UTC,ms>"][..]),
            ParamType::Degrees { .. } => (is_numeric(value.ty.ty), NUMERIC),
            ParamType::Point => (value.ty.ty == Type::Point, &["Point<OGC:CRS84>"][..]),
            ParamType::ProjectedPolygon => (
                matches!(
                    value.ty.ty,
                    Type::WebMercatorPolygon | Type::WebMercatorMultiPolygon
                ),
                &["Polygon<EPSG:3857>", "MultiPolygon<EPSG:3857>"][..],
            ),
            ParamType::SphericalPolygon => (
                matches!(value.ty.ty, Type::Polygon | Type::MultiPolygon),
                &["Polygon<OGC:CRS84>", "MultiPolygon<OGC:CRS84>"][..],
            ),
            ParamType::ProjectedPoint => {
                (value.ty.ty == Type::WebMercator, &["Point<EPSG:3857>"][..])
            }
            ParamType::H3Cell => (matches!(value.ty.ty, Type::H3Cell(_)), &["H3Cell<R>"][..]),
            ParamType::ConstantInteger { .. } => (value.ty.ty == Type::Int64, &["Int64"][..]),
        };
        if !type_fits {
            self.wrong_type(value.span, &what, types, value.ty);
            return None;
        }
        let needs_constant = matches!(param.accepts, ParamType::ConstantInteger { .. });
        if needs_constant && !matches!(value.kind, ExprKind::Integer(_)) {
            self.report(
                Code::TypeNotConstant,
                value.span,
                format!("{what} must be an integer constant."),
                json!({"constant": true}),
                json!({"constant": false}),
                Some("A constant is made of integer literals, `+`, `-` and `*`.".into()),
            );
            return None;
        }
        if value.ty.nullable {
            let hint = match value.kind {
                ExprKind::Field(field) => format!(
                    "`filter is_present({})` in an earlier stage makes the field non-null. It \
                     drops the rows where the field is null.",
                    self.fields[field.0].name
                ),
                _ => "The value is non-null when every field in it is.".into(),
            };
            self.report(
                Code::TypeNullable,
                value.span,
                format!("{what} must not be null, and this value can be."),
                json!({"nullable": false}),
                json!({"nullable": true, "type": value.ty.to_string()}),
                Some(hint),
            );
            return None;
        }
        let (kind, min, max) = match param.accepts {
            ParamType::Degrees { max } => ("number", -i64::from(max), i64::from(max)),
            ParamType::ConstantInteger { min, max } => ("integer", min, max),
            ParamType::ProjectedPolygon | ParamType::SphericalPolygon => return Some(value),
            ParamType::Any
            | ParamType::Timestamp
            | ParamType::Point
            | ParamType::ProjectedPoint
            | ParamType::H3Cell => return Some(value),
        };
        let (in_range, actual) = match value.kind {
            ExprKind::Integer(v) => ((min..=max).contains(&v), json!(v)),
            // The bounds of a Float64 are whole degrees, so this is exact.
            ExprKind::Float(v) => ((min as f64..=max as f64).contains(&v), json!(v)),
            // A run checks what the compiler cannot know.
            _ => return Some(value),
        };
        if !in_range {
            self.report(
                Code::TypeOutOfRange,
                value.span,
                format!("{what} is outside its range from {min} to {max}."),
                json!({"type": kind, "min": min, "max": max}),
                json!({ "value": actual }),
                None,
            );
            return None;
        }
        Some(value)
    }
}

fn is_numeric(ty: Type) -> bool {
    matches!(ty, Type::Int64 | Type::Float64)
}

fn ungroup(mut expr: &ast::Expr) -> &ast::Expr {
    while let ast::ExprKind::Group(inner) = &expr.kind {
        expr = inner;
    }
    expr
}

/// An integer constant as a Float64, if one has exactly the same value.
fn exact_float(expr: Expr) -> Option<Expr> {
    let ExprKind::Integer(value) = expr.kind else {
        return None;
    };
    let float = value as f64;
    // Int64 is too narrow here, because the largest Int64 rounds up to 2^63.
    (float as i128 == i128::from(value)).then_some(Expr {
        kind: ExprKind::Float(float),
        ty: ValueType {
            ty: Type::Float64,
            nullable: false,
        },
        span: expr.span,
    })
}

fn parameters(builtin: &Builtin) -> Value {
    names("arguments", builtin.params.iter().map(|param| param.name))
}

/// What is available, as `{key: [names], "count": number of all names}`.
fn names<'n>(key: &str, all: impl ExactSizeIterator<Item = &'n str>) -> Value {
    let count = all.len();
    let listed: Vec<&str> = all
        .take(MAX_LISTED_NAMES)
        .filter(|name| name.len() <= MAX_LISTED_NAME_BYTES)
        .collect();
    json!({ key: listed, "count": count })
}

enum ParsedZones<'a> {
    Inline(Vec<crate::spatial::Zone>),
    Dataset(&'a str, Span),
}

/// These forms construct a relation. They are valid only in a join stage.
fn parse_join(
    expr: &ast::Expr,
) -> Result<(&str, Span, crate::spatial::Predicate, ParsedZones<'_>), &'static str> {
    use crate::spatial::{self, Predicate, Zone};
    const FORM: &str =
        "Expected within(position, zones_3857(...)) or covers(zones_3857(...), position).";
    let ast::ExprKind::Call(call) = &expr.kind else {
        return Err(FORM);
    };
    let (point, relation, predicate) = match (
        call.function.name.as_str(),
        &call.positional[..],
        &call.named[..],
    ) {
        ("within", [p, z], []) => (ungroup(p), ungroup(z), Predicate::Within),
        ("covers", [z, p], []) => (ungroup(p), ungroup(z), Predicate::Covers),
        _ => return Err(FORM),
    };
    let ast::ExprKind::Field(name) = &point.kind else {
        return Err("Expected a projected point field.");
    };
    let ast::ExprKind::Call(zones) = &relation.kind else {
        return Err(FORM);
    };
    if zones.function.name != "zones_3857" || !zones.named.is_empty() {
        return Err(FORM);
    }
    if let [source] = &zones.positional[..] {
        let source = ungroup(source);
        if let ast::ExprKind::Field(dataset) = &source.kind {
            return Ok((
                name,
                point.span,
                predicate,
                ParsedZones::Dataset(dataset, source.span),
            ));
        }
    }
    let mut areas = Vec::new();
    for pair in zones.positional.chunks(2) {
        let [label, text] = pair else {
            return Err("Expected pairs of zone label and polygon coordinates.");
        };
        let (ast::ExprKind::Str(label), ast::ExprKind::Str(text)) =
            (&ungroup(label).kind, &ungroup(text).kind)
        else {
            return Err("Zone labels and coordinates must be string literals.");
        };
        areas.push(Zone::parse(label, text)?);
    }
    spatial::validate(&areas)?;
    Ok((name, point.span, predicate, ParsedZones::Inline(areas)))
}
