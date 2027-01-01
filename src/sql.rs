//! Turns the logical IR into the SQL of a [`Query`] for DuckDB.
//!
//! Each node except a sort becomes one common table expression, named like the
//! node (`n1`). A field is a column named by its ID (`f1`), and a point is the
//! pair `f1_lon`, `f1_lat` or `f1_x`, `f1_y`. Names and literals stay outside the SQL.
//! Each literal gets one typed parameter, even when a coordinate expression
//! is used again in the validation branches.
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
use crate::job::{
    Column, ColumnType, OutputColumn, Parameter, Query, H3_POLAR_MARK, SCHEMA_MARK,
    WEB_MERCATOR_MARK,
};
use crate::registry::{BuiltinId, BUILTINS};
use crate::semantics::{CompareOp, SortDirection, Type};
use crate::spatial::ZoneSource;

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
        processed_sql: compiler.count(compiler.join.as_ref().map_or(processed, |(n, _)| *n)),
        join: compiler.join.as_ref().map(|(n, join)| {
            let Operation::SpatialJoin {
                predicate,
                zones_3857,
                ..
            } = &join.operation
            else {
                unreachable!("join operation")
            };
            let (zones, dataset) = match zones_3857 {
                ZoneSource::Inline(zones) => (zones.clone(), None),
                ZoneSource::Dataset(right) => (Vec::new(), Some(right.dataset.clone())),
            };
            crate::job::JoinQuery {
                predicate: *predicate,
                zones,
                dataset,
                can_reduce_pairs: ir.nodes.iter().skip_while(|node| node.id != join.id).any(
                    |node| {
                        matches!(
                            node.operation,
                            Operation::Filter { .. } | Operation::Aggregate { .. }
                        )
                    },
                ),
                counts_sql: format!(
                    "{} SELECT count(*), count(*) FILTER (WHERE n > 1), \
                     coalesce(sum(n), 0)::BIGINT FROM \
                     (SELECT count(*) AS n FROM {} GROUP BY geox_left_id) AS pairs",
                    compiler.with(n + 1),
                    join.id
                ),
            }
        }),
        groups_sql: groups.map(|groups| compiler.count(groups)),
        parameters: compiler.parameters,
        output: output
            .iter()
            .map(|field| OutputColumn {
                name: field.field.name.clone(),
                storage: match field.ty {
                    Type::H3Cell(_) => Some(ColumnType::String),
                    ty => ColumnType::from_type(ty),
                },
                nullable: field.nullable,
                json: field.ty.is_geometry(),
            })
            .collect(),
    })
}

fn input_column(field: &OutputField) -> Column {
    Column {
        name: field.field.name.clone(),
        ty: ColumnType::from_type(field.ty).expect("a dataset cannot declare a derived type"),
    }
}

#[derive(Default)]
struct Compiler<'a> {
    /// The name and the query of each common table expression, in order.
    relations: Vec<(String, String)>,
    /// Appended in relation order so every count uses a contiguous prefix.
    parameters: Vec<Parameter>,
    /// Queries that return no row, or fail when the data breaks a rule.
    checks: Vec<String>,
    /// How many relations stand before the first aggregation.
    aggregation: Option<usize>,
    /// Number of preceding relations and the sole spatial join.
    join: Option<(usize, &'a Node)>,
    /// The keys of the last sort that still orders the rows.
    order: &'a [SortKey],
}

impl<'a> Compiler<'a> {
    fn node(&mut self, node: &'a Node) {
        let mut expressions = Expressions {
            parameters: &mut self.parameters,
            ranges: Vec::new(),
        };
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
                let predicate = expressions.scalar(predicate);
                let columns = columns(node.output.iter());
                format!("SELECT {columns} FROM {input} WHERE {predicate}")
            }
            Operation::Derive { field, value } => {
                let value = match expressions.expression(value) {
                    Value::Scalar(value) => format!("{value} AS {}", field.id),
                    Value::WebMercator { x, y } => {
                        format!("{x} AS {0}_x, {y} AS {0}_y", field.id)
                    }
                    Value::Point { lon, lat } => {
                        format!("{lon} AS {0}_lon, {lat} AS {0}_lat", field.id)
                    }
                };
                format!("SELECT *, {value} FROM {input}")
            }
            Operation::SpatialJoin {
                field,
                position,
                zones_3857,
                ..
            } => {
                self.join = Some((self.relations.len(), node));
                self.order = &[];
                // The internal ordinal distinguishes duplicates even if every
                // user-visible field is identical. Zone labels are parameters.
                let relation = match zones_3857 {
                    ZoneSource::Dataset(_) => "geox_zones".to_owned(),
                    ZoneSource::Inline(zones) => {
                        let values = zones
                            .iter()
                            .enumerate()
                            .map(|(i, zone)| {
                                let label =
                                    expressions.literal(&Literal::String(zone.label.clone()));
                                format!("({i}, {label})")
                            })
                            .collect::<Vec<_>>()
                            .join(", ");
                        format!("(VALUES {values})")
                    }
                };
                format!(
                    "SELECT pts.*, label AS {} FROM \
                     (SELECT *, row_number() OVER () AS geox_left_id FROM {input}) AS pts \
                     JOIN {relation} AS zones(idx, label) \
                     ON geox_matches({1}_x, {1}_y, idx)",
                    field.id, position.id
                )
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
                    let value = expressions.scalar(&aggregate.value);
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
        if !expressions.ranges.is_empty() {
            let checks = largest(&expressions.ranges);
            self.check(&checks, &input);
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
            .map(|field| match value_of(&field.field, field.ty) {
                Value::Scalar(name) => format!("({name} IS NULL)"),
                Value::Point { lon: x, lat: y } | Value::WebMercator { x, y } => {
                    format!("({x} IS NULL OR {y} IS NULL)")
                }
            })
            .collect();
        if !nulls.is_empty() {
            let message = "a field that is declared non-null holds a null";
            self.check(
                &format!("max(CAST(error('{SCHEMA_MARK}{message}') AS DOUBLE))"),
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
            Value::WebMercator { x, y } => format!("{x}, {y}"),
        })
        .collect();
    columns.join(", ")
}

/// The value of a result column in its published form.
fn published(field: &OutputField) -> String {
    match (value_of(&field.field, field.ty), field.ty) {
        (Value::Scalar(ms), Type::Timestamp) => {
            format!("strftime(epoch_ms({ms}), '%Y-%m-%dT%H:%M:%S.%gZ')")
        }
        // A valid coordinate is finite, and DuckDB writes a finite DOUBLE with
        // the fewest digits that give the same value, in the syntax of JSON.
        (Value::Point { lon, lat }, _) => format!(
            "'{{\"lon\":' || CAST({lon} AS VARCHAR) || ',\"lat\":' || CAST({lat} AS VARCHAR) || '}}'"
        ),
        (Value::WebMercator { x, y }, _) => format!(
            "'{{\"x\":' || CAST({x} AS VARCHAR) || ',\"y\":' || CAST({y} AS VARCHAR) || '}}'"
        ),
        (Value::Scalar(cell), Type::H3Cell(_)) => format!("lower(to_hex({cell}))"),
        (Value::Scalar(cell), Type::H3Boundary) => format!("geox_h3_boundary({cell})"),
        (Value::Scalar(value), _) => value,
    }
}

/// The SQL of a value. Each part can stand next to any operator.
enum Value {
    Scalar(String),
    Point { lon: String, lat: String },
    WebMercator { x: String, y: String },
}

fn value_of(field: &FieldRef, ty: Type) -> Value {
    let id = field.id;
    match ty {
        Type::Point => Value::Point {
            lon: format!("{id}_lon"),
            lat: format!("{id}_lat"),
        },
        Type::WebMercator => Value::WebMercator {
            x: format!("{id}_x"),
            y: format!("{id}_y"),
        },
        _ => Value::Scalar(id.to_string()),
    }
}

/// Expressions in one relation share the parameter list with all preceding
/// relations, but checks apply only to the rows reaching this one.
struct Expressions<'a> {
    parameters: &'a mut Vec<Parameter>,
    ranges: Vec<String>,
}

impl Expressions<'_> {
    fn literal(&mut self, value: &Literal) -> String {
        let (parameter, ty) = match value {
            Literal::Bool(v) => (Parameter::Bool(*v), "BOOLEAN"),
            Literal::Int64(v) => (Parameter::Int64(*v), "BIGINT"),
            Literal::Float64(v) => (Parameter::Float64(*v), "DOUBLE"),
            Literal::String(v) => (Parameter::String(v.clone()), "VARCHAR"),
        };
        self.parameters.push(parameter);
        // Tell the planner the type even before the values are bound.
        format!("CAST(${} AS {ty})", self.parameters.len())
    }

    fn scalar(&mut self, expr: &Expr) -> String {
        match self.expression(expr) {
            Value::Scalar(value) => value,
            Value::Point { .. } | Value::WebMercator { .. } => {
                unreachable!("a scalar was expected")
            }
        }
    }

    /// Collects any coordinate checks for this relation.
    fn expression(&mut self, expr: &Expr) -> Value {
        Value::Scalar(match &expr.kind {
            ExprKind::Literal { value } => self.literal(value),
            ExprKind::Field(field) => return value_of(field, expr.ty),
            ExprKind::Call { function, args } => return self.call(function, args),
            ExprKind::Negate { value } => format!("(-{})", self.scalar(value)),
            ExprKind::Not { value } => format!("(NOT {})", self.scalar(value)),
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
                let a = self.scalar(left);
                let b = self.scalar(right);
                if left.ty == Type::Float64 {
                    // DuckDB orders NaN above infinity and equates it to itself.
                    // Guard the comparison itself, so even under NOT or in a
                    // projected Bool only != holds for unordered operands.
                    // Each operand is compiled once, reusing bound parameters.
                    let unordered = matches!(comparison, CompareOp::NotEq);
                    format!(
                        "(CASE WHEN isnan({a}) OR isnan({b}) THEN {unordered} \
                         ELSE {a} {operator} {b} END)"
                    )
                } else {
                    format!("({a} {operator} {b})")
                }
            }
            ExprKind::And { operands } => self.joined(operands, " AND "),
            ExprKind::Or { operands } => self.joined(operands, " OR "),
            // DuckDB gives an error on overflow and an infinity for 1.0 / 0.0.
            // Neither is a rule of the language, so there is nothing to generate.
            ExprKind::Arithmetic { .. } => {
                unreachable!("lowering marks all arithmetic as unspecified")
            }
        })
    }

    fn joined(&mut self, operands: &[Expr], operator: &str) -> String {
        let operands: Vec<String> = operands.iter().map(|o| self.scalar(o)).collect();
        format!("({})", operands.join(operator))
    }

    fn call(&mut self, function: &str, args: &[Argument]) -> Value {
        let builtin = BUILTINS.iter().find(|b| b.operator_id == function);
        let id = builtin.expect("the registry holds every function").id;
        Value::Scalar(match (id, args) {
            (BuiltinId::UtcWindow, [instant, hours]) => {
                let ms = self.scalar(&instant.value);
                let hours = self.scalar(&hours.value);
                // The type checker bounds the positive duration in milliseconds.
                // For nonnegative instants this integer product never exceeds ms.
                let width = format!("({hours} * 3600000)");
                format!("(({ms} // {width}) * {width})")
            }
            (BuiltinId::IsPresent, [value]) => match self.expression(&value.value) {
                Value::Scalar(value) => format!("({value} IS NOT NULL)"),
                // Keep both coordinates in the statement, including their
                // parameters, even though a valid point is always present.
                Value::Point { lon, lat } => format!("({lon} IS NOT NULL AND {lat} IS NOT NULL)"),
                Value::WebMercator { x, y } => format!("({x} IS NOT NULL AND {y} IS NOT NULL)"),
            },
            (BuiltinId::Point, [lon, lat]) => {
                return Value::Point {
                    lon: self.coordinate(lon),
                    lat: self.coordinate(lat),
                }
            }
            (BuiltinId::H3, [position, resolution]) => {
                let Value::Point { lon, lat } = self.expression(&position.value) else {
                    unreachable!("h3 takes a point")
                };
                let resolution = self.scalar(&resolution.value);
                format!("geox_h3({lat}, {lon}, CAST({resolution} AS INTEGER))")
            }
            (BuiltinId::H3Parent, [cell, resolution]) => {
                let cell = self.scalar(&cell.value);
                let resolution = self.scalar(&resolution.value);
                format!("geox_h3_parent({cell}, CAST({resolution} AS INTEGER))")
            }
            (BuiltinId::H3Boundary | BuiltinId::H3Area, [cell]) => {
                let cell = self.scalar(&cell.value);
                let checked = format!("geox_h3_measurable({cell})");
                self.ranges.push(format!(
                    "CASE WHEN {cell} IS NOT NULL AND {checked} IS NULL THEN CAST(error('{H3_POLAR_MARK}') AS DOUBLE) END"
                ));
                if id == BuiltinId::H3Area {
                    format!("geox_h3_area({checked})")
                } else {
                    // Carry the boundary's cell ID until publication.
                    checked
                }
            }
            (BuiltinId::WebMercator, [position]) => return self.web_mercator(position),
            (BuiltinId::PlanarArea | BuiltinId::SphericalArea, [geometry]) => {
                let geometry = self.scalar(&geometry.value);
                let area = format!("geox_{function}({geometry})");
                // A later projection must not mask failed numeric validation.
                self.ranges.push(format!("-{area}"));
                area
            }
            (BuiltinId::PlanarDistance | BuiltinId::GreatCircleDistance, [start, end]) => {
                let start = self.expression(&start.value);
                let end = self.expression(&end.value);
                match (start, end) {
                    (Value::WebMercator { x, y }, Value::WebMercator { x: u, y: v }) => {
                        format!("geox_planar_distance({x}, {y}, {u}, {v})")
                    }
                    (Value::Point { lon, lat }, Value::Point { lon: u, lat: v }) => {
                        format!("geox_great_circle_distance({lon}, {lat}, {u}, {v})")
                    }
                    _ => unreachable!("distance arguments share a checked CRS"),
                }
            }
            (BuiltinId::InverseWebMercator, [position]) => {
                let Value::WebMercator { x, y } = self.expression(&position.value) else {
                    unreachable!("inverse_web_mercator takes a projected point")
                };
                // Avoid returning 180.00000000000003 at the exact map edge.
                let max = crate::registry::WEB_MERCATOR_MAX_X;
                return Value::Point {
                    lon: format!("(CASE WHEN {x} = {max}e0 THEN 180e0 WHEN {x} = -{max}e0 THEN -180e0 ELSE degrees({x} / 6378137e0) END)"),
                    lat: format!("degrees(2e0 * atan(exp({y} / 6378137e0)) - pi() / 2e0)"),
                };
            }
            (BuiltinId::Count, []) => "count(*)".into(),
            _ => unreachable!("each call has the arguments of its builtin"),
        })
    }

    /// Spherical Mercator with the WGS 84 semi-major axis in metres.
    fn web_mercator(&mut self, position: &Argument) -> Value {
        let Value::Point { lon, mut lat } = self.expression(&position.value) else {
            unreachable!("web_mercator takes a geographic point")
        };
        if let Some(Range { min, max }) = position.runtime_latitude_range {
            // Invalid geographic coordinates become NULL in the pipeline.
            // Only classify a valid point as outside the projection domain.
            let inside = format!("({lat} BETWEEN {min}e0 AND {max}e0)");
            self.ranges.push(format!(
                "CASE WHEN {lon} IS NOT NULL AND NOT {inside} THEN CAST(error('{WEB_MERCATOR_MARK}') AS DOUBLE) END"
            ));
            lat = format!("(CASE WHEN {inside} THEN {lat} END)");
        }
        Value::WebMercator {
            x: format!("(6378137e0 * radians({lon}))"),
            y: format!("(6378137e0 * asinh(tan(radians({lat}))))"),
        }
    }

    /// A DOUBLE, or null when the value is outside its range. The range holds only
    /// integers that DOUBLE represents exactly, and rounding keeps the order, so an
    /// Int64 is inside before the conversion exactly when it is inside after it.
    fn coordinate(&mut self, argument: &Argument) -> String {
        let value = format!("CAST({} AS DOUBLE)", self.scalar(&argument.value));
        let Some(range) = argument.runtime_range else {
            return value;
        };
        assert_eq!(range.min, -range.max, "geox_degrees takes one bound");
        self.ranges
            .push(format!("geox_degrees({value}, {}e0)", range.max));
        // DuckDB sorts NaN above every number, so NaN is outside too.
        let Range { min, max } = range;
        format!("(CASE WHEN {value} BETWEEN {min}e0 AND {max}e0 THEN {value} END)")
    }
}

/// The largest result of the checks over all rows. It skips nulls.
fn largest(ranges: &[String]) -> String {
    let each: Vec<String> = ranges.iter().map(|r| format!("max({r})")).collect();
    format!("greatest({})", each.join(", "))
}
