//! Turns the logical IR into the SQL of a [`Query`] for DuckDB.
//!
//! Each node except a sort becomes one common table expression, named like the
//! node (`n1`). A field is a column named by its ID (`f1`), and a point is the
//! two columns `f1_lon` and `f1_lat`. No name of the program or the manifest
//! enters the SQL, and [`string`] is the only place that writes program text.
//!
//! DuckDB may drop an unused column, evaluate an expression on rows that an
//! earlier filter removes and reorder the operands of `AND`. A check inside
//! such an expression could therefore be skipped or fail for a row that never
//! reaches it. So no expression of the pipeline can fail. A coordinate outside
//! its range becomes null there, and [`Compiler::check`] tests it separately
//! on exactly the rows that reach the node. The checks are part of the result
//! query, which fails before it returns all rows when any of them fails.

use std::fmt::Write;

use crate::diagnostics::Span;
use crate::ir::{
    Argument, Expr, ExprKind, FieldRef, Ir, Literal, Node, Operation, OutputField, Range, SortKey,
    Unspecified,
};
use crate::job::{Column, ColumnType, OutputColumn, Query};
use crate::registry::{BuiltinId, BUILTINS};
use crate::semantics::{CompareOp, SortDirection, Type};

/// A node whose behavior the language does not define, so it is not run.
#[derive(Debug, PartialEq, Eq)]
pub struct Refusal {
    pub span: Span,
    pub unspecified: Vec<Unspecified>,
}

/// Takes O(n) time and space for an IR of size n whose expressions have a
/// bounded depth. Recursion follows the expressions, whose depth the parser
/// limits.
///
/// With several aggregations, `processed_sql` and `groups_sql` count the input
/// and the output of the first one. Only [`Query::sql`] checks the data, so the
/// other two are meaningful only when it succeeds.
///
/// # Errors
///
/// Returns the first node, in pipeline order, that lists anything unspecified.
///
/// # Panics
///
/// Panics when `ir` does not come from [`crate::ir::lower`].
pub fn compile(ir: &Ir) -> Result<Query, Refusal> {
    if let Some(node) = ir.nodes.iter().find(|node| !node.unspecified.is_empty()) {
        return Err(Refusal {
            span: node.span,
            unspecified: node.unspecified.clone(),
        });
    }
    let mut compiler = Compiler::default();
    for node in &ir.nodes {
        compiler.node(node);
    }
    let output = &ir.nodes.last().expect("the IR has a scan").output;
    let whole = compiler.relations.len();
    let (processed, groups) = match compiler.aggregation {
        Some(index) => (index, Some(index + 1)),
        None => (whole, None),
    };
    Ok(Query {
        input_columns: ir.nodes[0].output.iter().map(input_column).collect(),
        sql: compiler.result(output),
        processed_sql: compiler.count(processed),
        groups_sql: groups.map(|groups| compiler.count(groups)),
        output: output
            .iter()
            .map(|field| OutputColumn {
                name: field.field.name.clone(),
                json: field.ty == Type::Point,
            })
            .collect(),
    })
}

fn input_column(field: &OutputField) -> Column {
    Column {
        name: field.field.name.clone(),
        ty: match field.ty {
            Type::Bool => ColumnType::Bool,
            Type::Int64 => ColumnType::Int64,
            Type::Float64 => ColumnType::Float64,
            Type::String => ColumnType::String,
            Type::Point | Type::H3Cell(_) => unreachable!("a dataset declares only scalars"),
        },
    }
}

#[derive(Default)]
struct Compiler<'a> {
    /// The name and the query of each common table expression, in order.
    relations: Vec<(String, String)>,
    /// Queries that return no row, or fail when the data breaks a rule.
    checks: Vec<String>,
    /// How many relations stand before the first aggregation.
    aggregation: Option<usize>,
    /// The keys of the last sort that still orders the rows.
    order: &'a [SortKey],
}

impl<'a> Compiler<'a> {
    fn node(&mut self, node: &'a Node) {
        let mut ranges = Vec::new();
        let input = self.relations.last().map(|(name, _)| name.clone());
        let input = input.unwrap_or_default();
        let query = match &node.operation {
            Operation::Scan { .. } => {
                // The aliases go by position, because DuckDB ignores the case
                // of names and GeoX does not.
                let columns = columns(node.output.iter());
                format!("SELECT {columns} FROM input AS t({columns})")
            }
            Operation::Filter { predicate } => {
                let predicate = scalar(predicate, &mut ranges);
                let columns = columns(node.output.iter());
                format!("SELECT {columns} FROM {input} WHERE {predicate}")
            }
            Operation::Derive { field, value } => {
                let value = match expression(value, &mut ranges) {
                    Value::Scalar(value) => format!("{value} AS {}", field.id),
                    Value::Point { lon, lat } => {
                        format!("{lon} AS {0}_lon, {lat} AS {0}_lat", field.id)
                    }
                };
                format!("SELECT *, {value} FROM {input}")
            }
            Operation::Select { .. } => {
                format!("SELECT {} FROM {input}", columns(node.output.iter()))
            }
            Operation::Aggregate { keys, aggregates } => {
                self.aggregation.get_or_insert(self.relations.len());
                self.order = &[];
                let keys = columns(node.output.iter().take(keys.len()));
                let mut query = format!("SELECT {keys}");
                for aggregate in aggregates {
                    let value = scalar(&aggregate.value, &mut ranges);
                    write!(query, ", {value} AS {}", aggregate.field.id).unwrap();
                }
                write!(query, " FROM {input} GROUP BY {keys}").unwrap();
                query
            }
            // Only the order of the whole result can be relied on.
            Operation::Sort { keys } => {
                self.order = keys;
                return;
            }
        };
        if !ranges.is_empty() {
            self.check(&largest(&ranges), &input);
        }
        self.relations.push((node.id.to_string(), query));
        if matches!(node.operation, Operation::Scan { .. }) {
            self.declared_non_null(node);
        }
    }

    /// Every later type relies on the declared ones.
    fn declared_non_null(&mut self, scan: &Node) {
        let required = scan.output.iter().filter(|field| !field.nullable);
        let nulls: Vec<String> = required
            .map(|field| format!("({} IS NULL)", field.field.id))
            .collect();
        if !nulls.is_empty() {
            let message = "a field that is declared non-null holds a null";
            self.check(
                &format!("max(CAST(error('{message}') AS DOUBLE))"),
                &format!("{} WHERE {}", scan.id, nulls.join(" OR ")),
            );
        }
    }

    /// Adds a check that evaluates `value` over the rows of `from`. The value
    /// is null or at most 180, so no row passes the condition. DuckDB cannot
    /// know that and has to compute the value.
    fn check(&mut self, value: &str, from: &str) {
        self.checks.push(format!(
            "(SELECT {value} AS v FROM {from}) AS c WHERE v > 360e0"
        ));
    }

    /// The `WITH` clause of the first `count` relations.
    fn with(&self, count: usize) -> String {
        let relations: Vec<String> = self.relations[..count]
            .iter()
            .map(|(name, query)| format!("{name} AS ({query})"))
            .collect();
        format!("WITH {}", relations.join(", "))
    }

    /// Counts the rows of relation number `last`, counted from 1.
    fn count(&self, last: usize) -> String {
        let name = &self.relations[last - 1].0;
        format!("{} SELECT count(*) FROM {name}", self.with(last))
    }

    fn result(&self, output: &[OutputField]) -> String {
        let (root, _) = self.relations.last().expect("the IR has a scan");
        let columns = columns(output.iter());
        let mut rows = format!("SELECT {columns} FROM {root}");
        let nulls = vec!["NULL"; columns.split(", ").count()].join(", ");
        for check in &self.checks {
            write!(rows, " UNION ALL SELECT {nulls} FROM {check}").unwrap();
        }
        // The aliases differ from all fields, so ORDER BY means the field.
        let values: Vec<String> = output
            .iter()
            .enumerate()
            .map(|(index, field)| format!("{} AS o{}", published(field), index + 1))
            .collect();
        let mut sql = format!(
            "{} SELECT {} FROM ({rows}) AS r",
            self.with(self.relations.len()),
            values.join(", ")
        );
        for (index, key) in self.order.iter().enumerate() {
            let start = if index == 0 { " ORDER BY" } else { "," };
            let direction = match key.direction {
                SortDirection::Asc => "ASC",
                SortDirection::Desc => "DESC",
            };
            write!(sql, "{start} r.{} {direction}", key.field.id).unwrap();
        }
        sql
    }
}

/// The columns of `fields`, separated by `, `.
fn columns<'f>(fields: impl Iterator<Item = &'f OutputField>) -> String {
    let columns: Vec<String> = fields
        .map(|field| match value_of(&field.field, field.ty) {
            Value::Scalar(column) => column,
            Value::Point { lon, lat } => format!("{lon}, {lat}"),
        })
        .collect();
    columns.join(", ")
}

/// The value of a result column in its published form.
fn published(field: &OutputField) -> String {
    match (value_of(&field.field, field.ty), field.ty) {
        // A valid coordinate is finite, and DuckDB writes a finite DOUBLE with
        // the fewest digits that give the same value, in the syntax of JSON.
        (Value::Point { lon, lat }, _) => format!(
            "'{{\"lon\":' || CAST({lon} AS VARCHAR) || ',\"lat\":' || CAST({lat} AS VARCHAR) || '}}'"
        ),
        (Value::Scalar(cell), Type::H3Cell(_)) => format!("lower(to_hex({cell}))"),
        (Value::Scalar(value), _) => value,
    }
}

/// The SQL of a value. Each part can stand next to any operator.
enum Value {
    Scalar(String),
    Point { lon: String, lat: String },
}

fn value_of(field: &FieldRef, ty: Type) -> Value {
    let id = field.id;
    match ty {
        Type::Point => Value::Point {
            lon: format!("{id}_lon"),
            lat: format!("{id}_lat"),
        },
        _ => Value::Scalar(id.to_string()),
    }
}

fn scalar(expr: &Expr, ranges: &mut Vec<String>) -> String {
    match expression(expr, ranges) {
        Value::Scalar(value) => value,
        Value::Point { .. } => unreachable!("only is_present and h3 take a point"),
    }
}

/// Adds the checks that the run needs to `ranges`. The SQL has the exact type
/// of `expr`, because DuckDB would give a small integer the type INTEGER and a
/// decimal the type DECIMAL.
fn expression(expr: &Expr, ranges: &mut Vec<String>) -> Value {
    Value::Scalar(match &expr.kind {
        ExprKind::Literal { value } => literal(value),
        ExprKind::Field(field) => return value_of(field, expr.ty),
        ExprKind::Call { function, args } => return call(function, args, ranges),
        ExprKind::Negate { value } => format!("(-{})", scalar(value, ranges)),
        ExprKind::Not { value } => format!("(NOT {})", scalar(value, ranges)),
        ExprKind::Compare {
            comparison,
            left,
            right,
        } => {
            let operator = match comparison {
                CompareOp::Eq => "=",
                CompareOp::NotEq => "<>",
                CompareOp::Lt => "<",
                CompareOp::LtEq => "<=",
                CompareOp::Gt => ">",
                CompareOp::GtEq => ">=",
            };
            let left = scalar(left, ranges);
            format!("({left} {operator} {})", scalar(right, ranges))
        }
        ExprKind::And { operands } => joined(operands, " AND ", ranges),
        ExprKind::Or { operands } => joined(operands, " OR ", ranges),
        // DuckDB gives an error on overflow and an infinity for 1.0 / 0.0.
        // Neither is a rule of the language, so there is nothing to generate.
        ExprKind::Arithmetic { .. } => {
            unreachable!("lowering marks all arithmetic as unspecified")
        }
    })
}

fn joined(operands: &[Expr], operator: &str, ranges: &mut Vec<String>) -> String {
    let operands: Vec<String> = operands.iter().map(|o| scalar(o, ranges)).collect();
    format!("({})", operands.join(operator))
}

fn call(function: &str, args: &[Argument], ranges: &mut Vec<String>) -> Value {
    let builtin = BUILTINS.iter().find(|b| b.operator_id == function);
    let id = builtin.expect("the registry holds every function").id;
    Value::Scalar(match (id, args) {
        (BuiltinId::IsPresent, [value]) => match expression(&value.value, ranges) {
            Value::Scalar(value) => format!("({value} IS NOT NULL)"),
            Value::Point { .. } => "TRUE".into(),
        },
        (BuiltinId::Point, [lon, lat]) => {
            return Value::Point {
                lon: coordinate(lon, ranges),
                lat: coordinate(lat, ranges),
            }
        }
        (BuiltinId::H3, [position, resolution]) => {
            let Value::Point { lon, lat } = expression(&position.value, ranges) else {
                unreachable!("h3 takes a point")
            };
            let resolution = scalar(&resolution.value, ranges);
            format!("geox_h3({lat}, {lon}, CAST({resolution} AS INTEGER))")
        }
        (BuiltinId::Count, []) => "count(*)".into(),
        _ => unreachable!("each call has the arguments of its builtin"),
    })
}

/// A DOUBLE, or null when the value is outside its range. The range holds only
/// integers that DOUBLE represents exactly, and rounding keeps the order, so an
/// Int64 is inside before the conversion exactly when it is inside after it.
fn coordinate(argument: &Argument, ranges: &mut Vec<String>) -> String {
    let value = format!("CAST({} AS DOUBLE)", scalar(&argument.value, ranges));
    let Some(range) = argument.runtime_range else {
        return value;
    };
    assert_eq!(range.min, -range.max, "geox_degrees takes one bound");
    ranges.push(format!("geox_degrees({value}, {}e0)", range.max));
    // DuckDB sorts NaN above every number, so NaN is outside too.
    let Range { min, max } = range;
    format!("(CASE WHEN {value} BETWEEN {min}e0 AND {max}e0 THEN {value} END)")
}

/// The largest result of the checks over all rows. It skips nulls.
fn largest(ranges: &[String]) -> String {
    let each: Vec<String> = ranges.iter().map(|r| format!("max({r})")).collect();
    format!("greatest({})", each.join(", "))
}

fn literal(value: &Literal) -> String {
    match value {
        Literal::Bool(true) => "TRUE".into(),
        Literal::Bool(false) => "FALSE".into(),
        Literal::Int64(value) => format!("CAST({value} AS BIGINT)"),
        // The exponent makes it a DOUBLE at once. Without it DuckDB would read
        // a DECIMAL. Rust writes digits that round to the same value.
        Literal::Float64(value) => {
            assert!(value.is_finite(), "a literal is finite");
            format!("CAST({value:e} AS DOUBLE)")
        }
        Literal::String(value) => string(value),
    }
}

/// A VARCHAR with exactly the bytes of `value`. Anything but printable ASCII is
/// written in hexadecimal. A NUL would end the SQL early, and DuckDB rewrites
/// some Unicode spaces in SQL text.
fn string(value: &str) -> String {
    if value.bytes().all(|byte| matches!(byte, b' '..=b'~')) {
        return format!("'{}'", value.replace('\'', "''"));
    }
    let mut sql = String::from("decode(from_hex('");
    for byte in value.bytes() {
        write!(sql, "{byte:02x}").unwrap();
    }
    sql + "'))"
}
