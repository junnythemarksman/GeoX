//! The SQL of a program, checked as text. No test runs DuckDB.

use geox::ir::{ExprKind, Ir, Literal, Operation, Unspecified};
use geox::job::{Column, ColumnType, OutputColumn, Query};
use geox::sql::compile;

use crate::plan::{ir, manifest, manifest_text, SCHEMA};

/// Declares the fields `f1` to `f8`, in this order: b, i, f, s, bn, in, fn, sn.
fn lowered(name: &str, source: &str) -> Ir {
    ir(&manifest(name, &manifest_text(SCHEMA)), source)
}

fn query(name: &str, source: &str) -> Query {
    compile(&lowered(name, source)).unwrap()
}

/// The query of the common table expression `name`.
fn relation<'a>(sql: &'a str, name: &str) -> &'a str {
    let start = format!("{name} AS (");
    let rest = &sql[sql.find(&start).unwrap() + start.len()..];
    let mut depth = 1;
    let end = rest.find(|c| {
        depth += i32::from(c == '(') - i32::from(c == ')');
        depth == 0
    });
    &rest[..end.unwrap()]
}

/// The SQL of `value` in a derive.
fn derived(name: &str, value: &str) -> String {
    let sql = query(name, &format!("from d |> derive x = {value}")).sql;
    let relation = relation(&sql, "n2");
    let value = relation.strip_prefix("SELECT *, ").unwrap();
    value.strip_suffix(" AS f9 FROM n1").unwrap().to_owned()
}

#[test]
fn fixture() {
    let text = include_str!("../../fixtures/first-run/geox.toml");
    let source = include_str!("../../fixtures/first-run/main.geox");
    let query = compile(&ir(&manifest("sql-fixture", text), source)).unwrap();

    let to_cells = "WITH n1 AS (SELECT f1, f2 FROM input AS t(f1, f2)), \
        n2 AS (SELECT f1, f2 FROM n1 WHERE ((f1 IS NOT NULL) AND (f2 IS NOT NULL))), \
        n3 AS (SELECT *, \
        (CASE WHEN CAST(f1 AS DOUBLE) BETWEEN -180e0 AND 180e0 \
        THEN CAST(f1 AS DOUBLE) END) AS f3_lon, \
        (CASE WHEN CAST(f2 AS DOUBLE) BETWEEN -90e0 AND 90e0 \
        THEN CAST(f2 AS DOUBLE) END) AS f3_lat FROM n2), \
        n4 AS (SELECT *, \
        geox_h3(f3_lat, f3_lon, CAST(CAST(2 AS BIGINT) AS INTEGER)) AS f4 FROM n3)";
    let groups = "n5 AS (SELECT f4, count(*) AS f5 FROM n4 GROUP BY f4)";
    assert_eq!(
        query.sql,
        format!(
            "{to_cells}, {groups} SELECT lower(to_hex(f4)) AS o1, f5 AS o2 \
             FROM (SELECT f4, f5 FROM n5 \
             UNION ALL SELECT NULL, NULL FROM (SELECT greatest(\
             max(geox_degrees(CAST(f1 AS DOUBLE), 180e0)), \
             max(geox_degrees(CAST(f2 AS DOUBLE), 90e0))) AS v FROM n2) AS c \
             WHERE v > 360e0) AS r ORDER BY r.f4 ASC"
        )
    );
    assert_eq!(
        query.processed_sql,
        format!("{to_cells} SELECT count(*) FROM n4")
    );
    assert_eq!(
        query.groups_sql,
        Some(format!("{to_cells}, {groups} SELECT count(*) FROM n5"))
    );
    let column = |name: &str| Column {
        name: name.into(),
        ty: ColumnType::Float64,
    };
    assert_eq!(query.input_columns, [column("lon"), column("lat")]);
    let output = |name: &str| OutputColumn {
        name: name.into(),
        json: false,
    };
    assert_eq!(query.output, [output("cell"), output("events")]);
}

// Refusals.

#[test]
fn refuses_the_first_node_with_an_open_point() {
    let source = "from d |> filter b |> filter i + 1 == 2 |> derive x = f / 0.0 |> sort s";
    let ir = lowered("sql-refusal", source);
    let refusal = compile(&ir).unwrap_err();
    assert_eq!(refusal.unspecified, [Unspecified::IntegerOverflow]);
    let span = refusal.span;
    assert_eq!(&source[span.start()..span.end()], "filter i + 1 == 2");
}

#[test]
fn refuses_every_open_point() {
    use Unspecified as U;
    let counted = "summarize n = count() by i |> sort i";
    let cases: [(&str, &[Unspecified]); 14] = [
        ("filter not bn", &[U::NullOperand]),
        ("filter i == in", &[U::NullOperand]),
        ("derive x = -i", &[U::IntegerOverflow]),
        ("derive x = i - 1", &[U::IntegerOverflow]),
        ("derive x = f * 2.0", &[U::FloatNonFinite]),
        ("derive x = f / f", &[U::FloatNonFinite]),
        ("filter f == 0.0", &[U::NanComparison]),
        ("summarize n = count() by f", &[U::NanComparison]),
        ("filter s < \"a\"", &[U::ValueOrder]),
        ("summarize n = count() by sn", &[U::NullGroupKey]),
        ("sort in", &[U::NullPlacement, U::SortTies]),
        ("sort i", &[U::SortTies]),
        (&format!("{counted} |> filter n > 1"), &[U::OrderAfterSort]),
        (&format!("{counted} |> select n"), &[U::OrderAfterSort]),
    ];
    for (index, (stages, expected)) in cases.into_iter().enumerate() {
        let ir = lowered(&format!("sql-open-{index}"), &format!("from d |> {stages}"));
        assert_eq!(compile(&ir).unwrap_err().unspecified, expected, "{stages}");
    }
}

// Untrusted names and text.

#[test]
fn no_name_enters_the_sql() {
    let schema = "Lon = \"Float64\"\nlon = \"Float64\"\nn1 = \"Int64\"\nDROP = \"String\"\n";
    let source = "from d |> derive f1 = Lon |> derive geox_h3 = n1 |> derive N1 = DROP";
    let query = compile(&ir(&manifest("sql-names", &manifest_text(schema)), source)).unwrap();
    let names: Vec<&str> = query.output.iter().map(|o| o.name.as_str()).collect();
    assert_eq!(names, ["Lon", "lon", "n1", "DROP", "f1", "geox_h3", "N1"]);
    // DuckDB ignores case, so the two longitudes are told apart by position.
    assert_eq!(
        relation(&query.sql, "n1"),
        "SELECT f1, f2, f3, f4 FROM input AS t(f1, f2, f3, f4)"
    );
    assert_eq!(relation(&query.sql, "n2"), "SELECT *, f1 AS f5 FROM n1");
    for name in ["Lon", "lon", "DROP", "geox_h3", "N1"] {
        assert!(!query.sql.contains(name), "{name}");
    }
}

#[test]
fn strings() {
    for (index, (literal, sql)) in [
        (r#""""#, "''"),
        (r#""a b~""#, "'a b~'"),
        (r#""'; DROP TABLE input; --""#, "'''; DROP TABLE input; --'"),
        (r#""\\' $1 ? \"""#, r#"'\'' $1 ? "'"#),
        (r#""a\n'""#, "decode(from_hex('610a27'))"),
        ("\"\u{a0}é\"", "decode(from_hex('c2a0c3a9'))"),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(derived(&format!("sql-strings-{index}"), literal), sql);
    }
}

#[test]
fn a_nul_does_not_end_the_sql() {
    let mut ir = lowered("sql-nul", "from d |> derive x = \"\"");
    let Operation::Derive { value, .. } = &mut ir.nodes[1].operation else {
        panic!("not a derive")
    };
    value.kind = ExprKind::Literal {
        value: Literal::String("a\0b".into()),
    };
    let sql = compile(&ir).unwrap().sql;
    assert!(!sql.contains('\0'));
    assert!(relation(&sql, "n2").contains("decode(from_hex('610062'))"));
}

// Expressions.

#[test]
fn literals_have_their_exact_type() {
    for (index, (literal, sql)) in [
        ("true", "TRUE"),
        ("5", "CAST(5 AS BIGINT)"),
        (
            "-9223372036854775807 - 1",
            "CAST(-9223372036854775808 AS BIGINT)",
        ),
        ("0.1", "CAST(1e-1 AS DOUBLE)"),
        ("-0.0", "CAST(-0e0 AS DOUBLE)"),
        ("5e-324", "CAST(5e-324 AS DOUBLE)"),
        (
            "1.7976931348623157e308",
            "CAST(1.7976931348623157e308 AS DOUBLE)",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(derived(&format!("sql-literals-{index}"), literal), sql);
    }
}

#[test]
fn operators() {
    for (index, (value, sql)) in [
        ("-(-f)", "(-(-f3))"),
        ("not (b or b and b)", "(NOT (f1 OR (f1 AND f1)))"),
        ("(b or b) and not b", "((f1 OR f1) AND (NOT f1))"),
        ("(i == i) != b", "((f2 = f2) <> f1)"),
        ("s == \"a\"", "(f4 = 'a')"),
        ("i < i", "(f2 < f2)"),
        ("i <= i", "(f2 <= f2)"),
        ("i > i", "(f2 > f2)"),
        ("i >= i", "(f2 >= f2)"),
        ("is_present(sn)", "(f8 IS NOT NULL)"),
        ("is_present(point(0, 0))", "TRUE"),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(derived(&format!("sql-operators-{index}"), value), sql);
    }
}

// Operations.

#[test]
fn a_coordinate_is_checked_on_the_rows_of_its_own_node() {
    // The point is never used and the last filter drops most rows.
    let source = "from d |> filter i <= 180 |> derive p = point(i, 0) \
                  |> filter i == 1 |> select b";
    let query = query("sql-checks", source);
    let check = "SELECT NULL FROM (SELECT greatest(\
                 max(geox_degrees(CAST(f2 AS DOUBLE), 180e0))) AS v FROM n2) AS c";
    assert!(query.sql.contains(check), "{}", query.sql);
    // Everything outside the checks is free of functions that can fail.
    assert_eq!(query.sql.matches("geox_degrees").count(), 1);
    assert!(!query.processed_sql.contains("geox_degrees"));
}

#[test]
fn a_check_inside_a_condition_covers_every_row() {
    let query = query(
        "sql-check-filter",
        "from d |> filter b and is_present(point(f, f))",
    );
    assert_eq!(
        relation(&query.sql, "n2"),
        "SELECT f1, f2, f3, f4, f5, f6, f7, f8 FROM n1 WHERE (f1 AND TRUE)"
    );
    assert!(query
        .sql
        .contains("max(geox_degrees(CAST(f3 AS DOUBLE), 90e0))) AS v FROM n1)"));
}

#[test]
fn declared_non_null_fields_are_checked() {
    let query = query("sql-non-null", "from d |> select sn");
    let check = "FROM n1 WHERE (f1 IS NULL) OR (f2 IS NULL) OR (f3 IS NULL) OR (f4 IS NULL))";
    assert!(query.sql.contains(check), "{}", query.sql);
}

#[test]
fn points_and_cells_in_the_result() {
    let query = query(
        "sql-points",
        "from d |> derive p = point(lat: 1, lon: 2) |> derive c = h3(p, 0) |> select c, p",
    );
    assert!(query.sql.contains(
        "SELECT lower(to_hex(f10)) AS o1, \
         '{\"lon\":' || CAST(f9_lon AS VARCHAR) || ',\"lat\":' || CAST(f9_lat AS VARCHAR) || '}' \
         AS o2 FROM (SELECT f10, f9_lon, f9_lat FROM n4 UNION ALL SELECT NULL, NULL, NULL FROM"
    ));
    assert_eq!(
        query.output.iter().map(|o| o.json).collect::<Vec<_>>(),
        [false, true]
    );
}

#[test]
fn the_last_sort_orders_the_result() {
    let query = query(
        "sql-sort",
        "from d |> summarize n = count() by i |> sort i |> sort n desc, i",
    );
    assert!(query.sql.ends_with(" AS r ORDER BY r.f9 DESC, r.f2 ASC"));
    assert_eq!(query.sql.matches("ORDER BY").count(), 1);
}

#[test]
fn an_aggregation_drops_the_order() {
    let grouped = "from d |> summarize n = count() by i |> sort i |> summarize m = count() by n";
    let query = query("sql-order", grouped);
    assert!(!query.sql.contains("ORDER BY"));
    // The counts belong to the first aggregation. The sort adds no relation.
    assert!(query.processed_sql.ends_with(" SELECT count(*) FROM n1"));
    let groups = query.groups_sql.unwrap();
    assert!(groups.ends_with(" SELECT count(*) FROM n2"), "{groups}");
}

#[test]
fn without_an_aggregation_there_are_no_groups() {
    let query = query("sql-no-groups", "from d |> filter b |> select i");
    assert!(query.processed_sql.ends_with(" SELECT count(*) FROM n3"));
    assert_eq!(query.groups_sql, None);
}
