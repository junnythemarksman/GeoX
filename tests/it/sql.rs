//! The SQL of a program, checked as text. No test runs DuckDB.

use geox::ir::{ExprKind, Ir, Literal, Operation, Unspecified};
use geox::job::{Column, ColumnType, OutputColumn, Parameter, Query};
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

    assert_eq!(query.parameters, [Parameter::Int64(2)]);
    let to_cells = "WITH n1 AS (SELECT f1, f2 FROM input AS t(f1, f2)), \
        n2 AS (SELECT f1, f2 FROM n1 WHERE ((f1 IS NOT NULL) AND (f2 IS NOT NULL))), \
        n3 AS (SELECT *, \
        (CASE WHEN CAST(f1 AS DOUBLE) BETWEEN -180e0 AND 180e0 \
        THEN CAST(f1 AS DOUBLE) END) AS f3_lon, \
        (CASE WHEN CAST(f2 AS DOUBLE) BETWEEN -90e0 AND 90e0 \
        THEN CAST(f2 AS DOUBLE) END) AS f3_lat FROM n2), \
        n4 AS (SELECT *, \
        geox_h3(f3_lat, f3_lon, CAST(CAST($1 AS BIGINT) AS INTEGER)) AS f4 FROM n3)";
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
        storage: Some(if name == "cell" {
            ColumnType::String
        } else {
            ColumnType::Int64
        }),
        nullable: false,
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
        ("filter fn == 0.0", &[U::NullOperand]),
        ("summarize n = count() by f", &[U::NanComparison]),
        ("filter sn < \"a\"", &[U::NullOperand]),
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
fn strings_always_travel_outside_the_statement() {
    let mut statements = None;
    for (index, (literal, value)) in [
        (r#""""#, ""),
        (r#""a b~""#, "a b~"),
        (r#""'; DROP TABLE input; --""#, "'; DROP TABLE input; --"),
        (r#""\\' $1 ? \"""#, "\\' $1 ? \""),
        (r#""a\n'""#, "a\n'"),
        ("\"\u{a0}é\"", "\u{a0}é"),
    ]
    .into_iter()
    .enumerate()
    {
        let source = format!("from d |> filter s == {literal} |> summarize n = count() by i");
        let query = query(&format!("sql-strings-{index}"), &source);
        assert_eq!(query.parameters, [Parameter::String(value.into())]);
        let sql = [query.sql, query.processed_sql, query.groups_sql.unwrap()];
        for statement in &sql {
            assert!(statement.contains("(f4 = CAST($1 AS VARCHAR))"));
        }
        // Different literal values leave all three SQL texts identical.
        assert_eq!(statements.get_or_insert_with(|| sql.clone()), &sql);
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
    let query = compile(&ir).unwrap();
    assert!(!query.sql.contains('\0'));
    assert!(relation(&query.sql, "n2").contains("CAST($1 AS VARCHAR)"));
    assert_eq!(query.parameters, [Parameter::String("a\0b".into())]);
}

// Expressions.

#[test]
fn literals_have_their_exact_type() {
    use Parameter::*;
    for (index, (literal, ty, parameter)) in [
        ("true", "BOOLEAN", Bool(true)),
        ("5", "BIGINT", Int64(5)),
        ("-9223372036854775807 - 1", "BIGINT", Int64(i64::MIN)),
        ("0.1", "DOUBLE", Float64(0.1)),
        ("-0.0", "DOUBLE", Float64(-0.0)),
        ("5e-324", "DOUBLE", Float64(f64::from_bits(1))),
        ("1.7976931348623157e308", "DOUBLE", Float64(f64::MAX)),
    ]
    .into_iter()
    .enumerate()
    {
        let query = query(
            &format!("sql-literals-{index}"),
            &format!("from d |> derive x = {literal}"),
        );
        assert!(relation(&query.sql, "n2").contains(&format!("CAST($1 AS {ty})")));
        if let Float64(expected) = parameter {
            let Float64(actual) = query.parameters[0] else {
                panic!("expected a float")
            };
            assert_eq!(actual.to_bits(), expected.to_bits());
        }
        assert_eq!(query.parameters, [parameter]);
    }
}

#[test]
fn float_comparisons_reuse_typed_parameters_in_all_queries() {
    let query = query(
        "sql-unordered",
        "from d |> filter not (f >= 1) |> derive x = -f != f |> summarize n = count() by x",
    );
    assert_eq!(query.parameters, [Parameter::Float64(1.0)]);
    for sql in [query.sql, query.processed_sql, query.groups_sql.unwrap()] {
        assert!(relation(&sql, "n2").contains(
            "WHERE (NOT (CASE WHEN isnan(f3) OR isnan(CAST($1 AS DOUBLE)) THEN false \
             ELSE f3 >= CAST($1 AS DOUBLE) END))"
        ));
        assert!(relation(&sql, "n3")
            .contains("(CASE WHEN isnan((-f3)) OR isnan(f3) THEN true ELSE (-f3) <> f3 END)"));
    }
}

#[test]
fn counts_bind_only_the_prefix_before_a_late_filter() {
    let source = "from d |> filter i > 123456 |> summarize n = count() by i \
                  |> filter n > 654321 |> derive label = \"test text\"";
    let compiled = query("sql-param-counts", source);
    assert_eq!(
        compiled.parameters,
        [
            Parameter::Int64(123456),
            Parameter::Int64(654321),
            Parameter::String("test text".into())
        ]
    );
    assert_eq!(compiled, query("sql-param-repeat", source));
    for sql in [
        &compiled.sql,
        &compiled.processed_sql,
        compiled.groups_sql.as_ref().unwrap(),
    ] {
        assert!(sql.contains("$1"));
        assert!(!sql.contains("123456") && !sql.contains("654321") && !sql.contains("test text"));
    }
    assert!(compiled.sql.contains("$2") && compiled.sql.contains("$3"));
    assert!(!compiled.processed_sql.contains("$2"));
    assert!(!compiled.groups_sql.unwrap().contains("$2"));
}

#[test]
fn operators() {
    for (index, (value, sql)) in [
        ("-(-f)", "(-(-f3))"),
        ("not (b or b and b)", "(NOT (f1 OR (f1 AND f1)))"),
        ("(b or b) and not b", "((f1 OR f1) AND (NOT f1))"),
        ("(i == i) != b", "((f2 = f2) <> f1)"),
        ("s == \"a\"", "(f4 = CAST($1 AS VARCHAR))"),
        ("i < i", "(f2 < f2)"),
        ("i <= i", "(f2 <= f2)"),
        ("i > i", "(f2 > f2)"),
        ("i >= i", "(f2 >= f2)"),
        ("is_present(sn)", "(f8 IS NOT NULL)"),
        ("is_present(point(0, 0))",
          "(CAST(CAST($1 AS BIGINT) AS DOUBLE) IS NOT NULL AND CAST(CAST($2 AS BIGINT) AS DOUBLE) IS NOT NULL)"),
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
    let filter = relation(&query.sql, "n2");
    assert!(filter.contains("FROM n1 WHERE (f1 AND ("));
    assert_eq!(filter.matches("IS NOT NULL").count(), 2);
    assert!(query
        .sql
        .contains("max(geox_degrees(CAST(f3 AS DOUBLE), 90e0))) AS v FROM n1)"));
}

#[test]
fn declared_non_null_fields_are_checked() {
    let query = query("sql-non-null", "from d |> select sn");
    assert!(query.sql.contains("error('geox-schema: "));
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
fn a_complete_tuple_needs_no_hidden_key_or_deduplication() {
    let source = "from d |> select s, i, b |> sort b desc, s, i desc";
    let query = query("sql-full-tuple", source);
    assert!(query
        .sql
        .ends_with(" AS r ORDER BY r.f1 DESC, r.f4 ASC, r.f2 DESC"));
    assert!(!query.sql.contains("DISTINCT"));
    assert!(!query.sql.contains("GROUP BY"));
    assert_eq!(query.groups_sql, None);
}

#[test]
fn no_later_stage_can_hide_an_unproved_order() {
    use Unspecified::{OrderAfterSort, SortTies};
    for (index, (stages, expected)) in [
        ("select s, b |> sort s |> sort b, s", SortTies),
        ("select s, b |> sort s, b |> sort b", SortTies),
        ("sort b |> summarize n = count() by b |> sort b", SortTies),
        ("select s |> sort s |> filter s > \"a\"", OrderAfterSort),
        ("summarize n = count() by s |> select n |> derive s = n |> sort s", SortTies),
        ("derive p = point(0, 0) |> derive d = great_circle_distance(p, p) |> select d |> sort d", SortTies),
    ].into_iter().enumerate() {
        let plan = lowered(&format!("sql-ties-{index}"), &format!("from d |> {stages}"));
        assert_eq!(compile(&plan).unwrap_err().unspecified, [expected], "{stages}");
    }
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

#[test]
fn projection_keeps_both_axes_and_checks_even_a_discarded_result() {
    let q = query(
        "sql-projection",
        "from d |> derive p = point(i, f) |> derive m = web_mercator(p) \
         |> derive copy = m |> derive ok = is_present(copy) |> select copy, p, ok",
    );
    assert!(q.output[0].json && q.output[1].json && !q.output[2].json);
    assert!(q.sql.contains("radians(f9_lon)"));
    assert!(q.sql.contains("asinh(tan(radians(") && q.sql.contains("THEN f9_lat"));
    assert!(q.sql.contains("f10_x AS f11_x, f10_y AS f11_y"));
    assert!(q.sql.contains("f11_x IS NOT NULL AND f11_y IS NOT NULL"));
    let dropped = query(
        "sql-projection-dropped",
        "from d |> filter b |> derive m = web_mercator(point(40, f)) |> select i",
    );
    assert_eq!(dropped.parameters, [Parameter::Int64(40)]);
    assert!(dropped.sql.contains(geox::job::WEB_MERCATOR_MARK));
    assert!(dropped.sql.contains("AS v FROM n2"));
}

#[test]
fn spatial_join_hashes_inline_geometry_and_binds_labels() {
    let program = r#"from d |> derive p = web_mercator(point(0, 0))
        |> spatial_join zone = within(p, zones_3857("sensitive'--", "[[[0,0],[2,0],[0,2],[0,0]]]"))
        |> select zone"#;
    let plan = lowered("sql-join", program);
    let q = compile(&plan).unwrap();
    assert!(q.processed_sql.ends_with("SELECT count(*) FROM n2"));
    assert!(q.sql.contains("geox_matches(f9_x, f9_y, idx)"));
    assert!(!q.sql.contains("sensitive"));
    assert_eq!(
        q.parameters.last(),
        Some(&Parameter::String("sensitive'--".into()))
    );
    let join = q.join.unwrap();
    assert!(!join.can_reduce_pairs);
    assert!(join.counts_sql.contains("GROUP BY geox_left_id"));
    let original = plan.semantic_hash();
    for modified in [
        program.replace("sensitive", "updated"),
        program.replace("2,0", "3,0"),
    ] {
        assert_ne!(
            original,
            lowered("sql-join-change", &modified).semantic_hash()
        );
    }
    let normalized = program.replace(
        "[[[0,0],[2,0],[0,2],[0,0]]]",
        "[[[[0, 0],[2.0,0],[0,2],[0,0]]]]",
    );
    assert_eq!(
        original,
        lowered("sql-join-normalized", &normalized).semantic_hash()
    );
}
