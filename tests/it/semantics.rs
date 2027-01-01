//! Binding, types and the typed program, against the rules of spec/types.md.

use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use geox::diagnostics::Diagnostic;
use geox::manifest::{load, Manifest};
use geox::registry::{BuiltinId, BUILTINS};
use geox::semantics::{check, Expr, ExprKind, Operation, Program, SortDirection};
use geox::syntax::parser::parse;
use serde_json::json;

/// Fields ending in `n` are nullable.
static MANIFEST: LazyLock<Manifest> = LazyLock::new(|| {
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR")).join("semantics");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("geox.toml");
    let text = r#"
        [project]
        name = "test"
        language = "0.1"
        [datasets.d]
        path = "absent.csv"
        format = "csv"
        [datasets.d.schema]
        b = "Bool"
        i = "Int64"
        f = "Float64"
        g = "Float64"
        s = "String"
        bn = "Bool?"
        in = "Int64?"
        fn = "Float64?"
        gn = "Float64?"
        [datasets.parcels]
        path = "absent.parquet"
        format = "parquet"
        [datasets.parcels.schema]
        shape = "Polygon<OGC:CRS84>"
        map_shape = "Polygon<EPSG:3857>"
        parts = "MultiPolygon<OGC:CRS84>"
        map_parts = "MultiPolygon<EPSG:3857>"
        [policy]
        read_roots = ["."]
        write_roots = []
        network = false
        max_input_bytes = 1
        max_output_rows = 1
        timeout_ms = 1
    "#;
    fs::write(&path, text).unwrap();
    load(&path).unwrap()
});

fn run(source: &str) -> Result<Program, Vec<Diagnostic>> {
    check(&parse(source, "t.geox").unwrap(), &MANIFEST, "t.geox")
}

/// The program `from d` followed by `stages`.
fn typed(stages: &str) -> Program {
    run(&format!("from d {stages}")).unwrap_or_else(|errors| panic!("{stages}: {errors:?}"))
}

/// The code and the source text of each error.
fn errors_in(source: &str) -> Vec<(&'static str, &str)> {
    let errors = run(source).expect_err(source);
    let mut last = 0;
    errors
        .iter()
        .map(|error| {
            let location = error.span.as_ref().unwrap();
            assert_eq!(location.file, "t.geox");
            assert!(error.fixes.is_empty());
            assert!(last <= location.span.start(), "{source}");
            last = location.span.start();
            let text = &source[location.span.start()..location.span.end()];
            (error.code.as_str(), text)
        })
        .collect()
}

#[track_caller]
fn assert_errors(stages: &str, expected: &[(&str, &str)]) {
    assert_eq!(errors_in(&format!("from d {stages}")), expected, "{stages}");
}

/// The output as `name: type` entries.
fn output(stages: &str) -> String {
    let program = typed(stages);
    let entries = program.output.iter();
    let entries = entries.map(|o| format!("{}: {}", program.field(o.field).name, o.ty));
    entries.collect::<Vec<_>>().join(", ")
}

/// The type of an expression over the declared fields.
#[track_caller]
fn type_of(expression: &str) -> String {
    let output = output(&format!("|> derive x = {expression} |> select x"));
    output.strip_prefix("x: ").unwrap().to_owned()
}

fn derived(program: &Program, stage: usize) -> &Expr {
    match &program.stages[stage].operation {
        Operation::Derive { value, .. } => value,
        other => panic!("{other:?}"),
    }
}

#[test]
fn source_and_schemas() {
    let all = "b: Bool, i: Int64, f: Float64, g: Float64, s: String, \
               bn: Bool?, in: Int64?, fn: Float64?, gn: Float64?";
    assert_eq!(output(""), all);
    assert_eq!(output("|> derive x = 1"), format!("{all}, x: Int64"));
    assert_eq!(
        output("|> select s, bn, i"),
        "s: String, bn: Bool?, i: Int64"
    );
    // The keys come first. Fields that are neither are gone.
    assert_eq!(
        output("|> summarize n = count(), m = count() by fn, s |> sort m desc, s"),
        "fn: Float64?, s: String, n: Int64, m: Int64"
    );
    // An aggregate may take the name of a field that is not a key.
    assert_eq!(
        output("|> summarize i = count() by s"),
        "s: String, i: Int64"
    );
    // A dropped name is free again.
    assert_eq!(
        output("|> select i |> derive f = \"x\""),
        "i: Int64, f: String"
    );
    // Fields, functions and datasets have separate names.
    assert_eq!(
        output("|> derive d = 1 |> summarize count = count() by d"),
        "d: Int64, count: Int64"
    );
}

#[test]
fn expression_types() {
    for (expression, expected) in [
        ("true", "Bool"),
        ("1", "Int64"),
        ("1.0", "Float64"),
        ("\"a\"", "String"),
        ("in", "Int64?"),
        ("-i", "Int64"),
        ("-fn", "Float64?"),
        ("i + in", "Int64?"),
        ("i * 2 - 1", "Int64"),
        ("f / g", "Float64"),
        ("f + 1", "Float64"),
        ("1 + 2 * f", "Float64"),
        ("1 / f", "Float64"),
        ("1 / 2.0", "Float64"),
        ("i == 1", "Bool"),
        ("f < 1", "Bool"),
        ("1 < fn", "Bool?"),
        ("s >= \"a\"", "Bool"),
        ("b == true", "Bool"),
        ("not bn", "Bool?"),
        ("b and bn", "Bool?"),
        ("b or b", "Bool"),
        ("is_present(fn)", "Bool"),
        ("is_present(value: fn + 1)", "Bool"),
        ("is_present(i)", "Bool"),
        ("point(f, g)", "Point<OGC:CRS84>"),
        ("h3(point(f, g), 15)", "H3Cell<15>"),
        (
            "h3(resolution: 0, position: point(lat: f, lon: g))",
            "H3Cell<0>",
        ),
        ("h3(point(f, g), 1) == h3(point(g, f), 1)", "Bool"),
    ] {
        assert_eq!(type_of(expression), expected, "{expression}");
    }
}

#[test]
fn operand_type_errors() {
    for (expression, text) in [
        ("s + 1", "s"),
        ("-b", "b"),
        ("not i", "i"),
        ("b and i", "i"),
        ("s or b", "s"),
        ("i + f", "i + f"),
        ("1 * i - f", "1 * i - f"),
        ("i < 1.5", "i < 1.5"),
        ("s == 1", "s == 1"),
        ("b == 1", "b == 1"),
        // Integer division would lose the remainder.
        ("i / 2", "i / 2"),
        ("4 / 2", "4 / 2"),
        // 2^53 + 1 and the largest Int64 have no equal Float64.
        ("f + 9007199254740993", "f + 9007199254740993"),
        ("9223372036854775807 < f", "9223372036854775807 < f"),
        ("point(f, g) == point(f, g)", "point(f, g) == point(f, g)"),
        (
            "h3(point(f, g), 1) == h3(point(f, g), 2)",
            "h3(point(f, g), 1) == h3(point(f, g), 2)",
        ),
        ("point(s, g)", "s"),
        ("point(f, (b))", "b"),
        ("h3(f, 2)", "f"),
        ("h3(point(f, g), 2.0)", "2.0"),
        ("h3(point(f, g), s)", "s"),
    ] {
        assert_errors(
            &format!("|> derive x = {expression}"),
            &[("GX-TYPE-003", text)],
        );
    }
    assert_eq!(type_of("f + 9007199254740992"), "Float64");
}

#[test]
fn filter_takes_a_bool() {
    typed("|> filter bn");
    typed("|> filter in > 1 or bn");
    assert_errors("|> filter i", &[("GX-TYPE-003", "i")]);
    assert_errors("|> filter (\"true\")", &[("GX-TYPE-003", "\"true\"")]);
}

#[test]
fn refinement_needs_a_condition_that_must_hold() {
    for predicate in [
        "is_present(fn)",
        "is_present(value: (fn))",
        "(is_present(fn))",
        "b and (i > 1 and is_present(fn)) and bn",
    ] {
        let stages = format!("|> filter {predicate} |> derive x = point(fn, g)");
        let program = typed(&stages);
        let Operation::Filter { refined, .. } = &program.stages[0].operation else {
            panic!();
        };
        assert_eq!(refined.len(), 1);
        assert_eq!(program.field(refined[0]).name, "fn");
        // The declaration keeps its type.
        assert!(program.field(refined[0]).ty.nullable);
    }
    for predicate in [
        "is_present(fn) or b",
        "not is_present(fn)",
        "not (not is_present(fn))",
        "b and (is_present(fn) or b)",
        "is_present(fn) == true",
        "is_present(fn + 1)",
        "is_present(gn)",
        "fn > 0",
        "is_present(is_present(fn))",
    ] {
        assert_errors(
            &format!("|> filter {predicate} |> derive x = point(fn, g)"),
            &[("GX-TYPE-002", "fn")],
        );
    }
    // The filter refines later stages and not itself.
    let same_stage = "|> filter is_present(fn) and is_present(point(fn, g))";
    assert_errors(same_stage, &[("GX-TYPE-002", "fn")]);
}

#[test]
fn refinement_follows_the_field() {
    let filter = "|> filter is_present(fn)";
    assert_eq!(
        output(&format!(
            "{filter} |> derive x = fn + 1 |> select x, fn, gn"
        )),
        "x: Float64, fn: Float64, gn: Float64?"
    );
    assert_eq!(
        output(&format!("{filter} |> summarize n = count() by fn, in")),
        "fn: Float64, in: Int64?, n: Int64"
    );
    // A copy made before the filter is a field of its own.
    assert_eq!(
        output(&format!("|> derive x = fn {filter} |> select x, fn")),
        "x: Float64?, fn: Float64"
    );
    // A new field with an old name does not inherit the refinement.
    assert_eq!(
        output(&format!(
            "{filter} |> select gn |> derive fn = gn |> select fn"
        )),
        "fn: Float64?"
    );
}

#[test]
fn point_coordinates() {
    for arguments in ["i, i", "180, -90", "-180.0, 90.0", "1 + 1, 0"] {
        assert_eq!(type_of(&format!("point({arguments})")), "Point<OGC:CRS84>");
    }
    assert_errors(
        "|> derive x = point(lon: fn, lat: gn + 1)",
        &[("GX-TYPE-002", "fn"), ("GX-TYPE-002", "gn + 1")],
    );
    assert_errors(
        "|> derive x = point(lon: 181, lat: -90.5)",
        &[("GX-TYPE-001", "181"), ("GX-TYPE-001", "-90.5")],
    );
}

#[test]
fn resolution_is_a_constant_in_range() {
    let stage = |resolution| format!("|> derive x = h3(point(f, g), resolution: {resolution})");
    for (resolution, expected) in [("0", 0), ("(15)", 15), ("2 * 3 - 1", 5), ("-(-3)", 3)] {
        let program = typed(&stage(resolution));
        let ExprKind::Call { function, args } = &derived(&program, 0).kind else {
            panic!();
        };
        assert_eq!(*function, BuiltinId::H3);
        assert_eq!(args[1].kind, ExprKind::Integer(expected));
    }
    for (resolution, code, text) in [
        ("16", "GX-TYPE-001", "16"),
        ("(16)", "GX-TYPE-001", "16"),
        ("-1", "GX-TYPE-001", "-1"),
        ("15 + 1", "GX-TYPE-001", "15 + 1"),
        ("i", "GX-TYPE-004", "i"),
        ("in", "GX-TYPE-004", "in"),
        ("i * 0", "GX-TYPE-004", "i * 0"),
    ] {
        assert_errors(&stage(resolution), &[(code, text)]);
    }
    // A derived constant is a field and not a constant.
    assert_errors(
        "|> derive r = 2 |> derive x = h3(point(f, g), r)",
        &[("GX-TYPE-004", "r")],
    );
}

#[test]
fn integer_constants_must_fit() {
    let max = i64::MAX;
    assert_eq!(type_of(&format!("-{max} - 1")), "Int64");
    for expression in [
        format!("{max} + 1"),
        format!("-{max} - 2"),
        format!("{max} * 2"),
        format!("-(-{max} - 1)"),
    ] {
        let stage = format!("|> derive x = {expression}");
        assert_errors(&stage, &[("GX-TYPE-007", &expression)]);
    }
}

#[test]
fn names_that_do_not_exist() {
    assert_eq!(errors_in("from nope"), [("GX-BIND-002", "nope")]);
    assert_errors(
        "|> filter q > 1 |> derive x = q |> select x, Q |> sort Q, q",
        &[
            ("GX-BIND-001", "q"),
            ("GX-BIND-001", "q"),
            ("GX-BIND-001", "Q"),
            // The `Q` of `sort` follows from the one of `select`.
            ("GX-BIND-001", "q"),
        ],
    );
    assert_errors("|> summarize n = count() by q", &[("GX-BIND-001", "q")]);
    // A dropped field is unknown.
    assert_errors("|> select i |> sort f", &[("GX-BIND-001", "f")]);
    assert_errors(
        "|> summarize n = count() by i |> filter f > 1.0",
        &[("GX-BIND-001", "f")],
    );
    assert_errors(
        "|> derive x = foo(q, a: s + 1)",
        &[
            ("GX-BIND-003", "foo"),
            ("GX-BIND-001", "q"),
            ("GX-TYPE-003", "s"),
        ],
    );
    assert_errors("|> summarize n = sum(i) by s", &[("GX-BIND-003", "sum")]);
    // A field is no function, and a function is no field.
    assert_errors("|> derive x = i()", &[("GX-BIND-003", "i")]);
    assert_errors("|> derive x = count", &[("GX-BIND-001", "count")]);
}

#[test]
fn argument_binding() {
    for (call, expected) in [
        ("point(lon: f)", &[("GX-BIND-006", "point(lon: f)")][..]),
        ("point()", &[("GX-BIND-006", "point()")]),
        ("is_present()", &[("GX-BIND-006", "is_present()")]),
        ("point(f, g, i, s)", &[("GX-BIND-007", "i")]),
        ("point(1, 2, ((3)))", &[("GX-BIND-007", "3")]),
        // The missing `lat` is probably this one.
        (
            "point(lon: f, lt: q)",
            &[("GX-BIND-005", "lt"), ("GX-BIND-001", "q")],
        ),
        (
            "point(f, lon: g)",
            &[("GX-BIND-008", "lon"), ("GX-BIND-006", "point(f, lon: g)")],
        ),
        ("point(f, g, lat: g)", &[("GX-BIND-008", "lat")]),
        (
            "h3(resolution: 16)",
            &[("GX-BIND-006", "h3(resolution: 16)"), ("GX-TYPE-001", "16")],
        ),
    ] {
        let mut expected = expected.to_vec();
        let stages = format!("|> derive x = {call}");
        let source = format!("from d {stages}");
        let mut actual = errors_in(&source);
        expected.sort_unstable();
        actual.sort_unstable();
        assert_eq!(actual, expected, "{call}");
    }
    let program = run("from d |> derive x = point(f)").unwrap_err();
    assert_eq!(program[0].actual, Some(json!({"missing": ["lat"]})));
}

#[test]
fn aggregates_belong_in_summarize() {
    for (stages, text) in [
        ("|> derive x = count()", "count()"),
        ("|> filter count() > 1", "count()"),
        ("|> derive x = is_present(count())", "count()"),
    ] {
        assert_errors(stages, &[("GX-TYPE-005", text)]);
    }
    for value in ["1", "i", "count() + 1", "is_present(i)", "q"] {
        let stages = format!("|> summarize n = {value} by s");
        assert_errors(&stages, &[("GX-TYPE-006", value)]);
    }
    typed("|> summarize n = (count()) by s");
    // Only the count of rows exists.
    assert_errors("|> summarize n = count(fn) by s", &[("GX-BIND-007", "fn")]);
    assert_errors(
        "|> summarize n = count(rows: 1) by s",
        &[("GX-BIND-005", "rows")],
    );
}

#[test]
fn repeated_and_colliding_names() {
    for (stages, text) in [
        ("|> derive i = 1", "i"),
        ("|> derive x = 1 |> derive x = 2", "x"),
        ("|> select i, f, i", "i"),
        ("|> summarize n = count() by i, i", "i"),
        ("|> summarize n = count(), n = count() by i", "n"),
        ("|> summarize i = count() by i", "i"),
        ("|> sort i, f, i desc", "i"),
    ] {
        assert_errors(stages, &[("GX-BIND-004", text)]);
    }
    let source = "from d |> select i, f, i";
    let span = run(source).unwrap_err()[0].span.clone().unwrap().span;
    assert_eq!((span.start(), span.end()), (23, 24));
}

#[test]
fn points_are_no_keys() {
    let point = "|> derive p = point(f, g)";
    for stage in ["|> sort p", "|> summarize n = count() by p"] {
        assert_errors(&format!("{point} {stage}"), &[("GX-TYPE-003", "p")]);
    }
    assert_eq!(
        output(&format!("{point} |> select p")),
        "p: Point<OGC:CRS84>"
    );
}

#[test]
fn one_mistake_gives_one_error() {
    let rest = "|> derive c = h3(p, resolution: 2) |> summarize n = count() by c |> sort c, n";
    for (stages, expected) in [
        ("|> derive p = point(q, g)", ("GX-BIND-001", "q")),
        ("|> derive p = point(fn, g)", ("GX-TYPE-002", "fn")),
        // The rest of the predicate still refines `fn`.
        (
            "|> filter is_present(fn) and q |> derive p = point(fn, g)",
            ("GX-BIND-001", "q"),
        ),
        (
            "|> filter present(fn) |> derive p = point(fn, g)",
            ("GX-BIND-003", "present"),
        ),
        // Either meaning of `s` could be the intended one.
        (
            "|> derive s = 1.0 |> derive p = point(s, g)",
            ("GX-BIND-004", "s"),
        ),
    ] {
        assert_errors(&format!("{stages} {rest}"), &[expected]);
    }
    // Nothing is known about the fields of an unknown dataset, but the
    // rest of the program is still checked.
    assert_eq!(
        errors_in("from q |> filter is_present(a) |> derive c = h3(point(a, b), 16) |> sort z"),
        [("GX-BIND-002", "q"), ("GX-TYPE-001", "16")]
    );
}

#[test]
fn independent_errors_are_all_reported() {
    assert_errors(
        "|> filter s |> derive x = h3(point(q, 91), 16) |> select i, i |> sort zz",
        &[
            ("GX-TYPE-003", "s"),
            ("GX-BIND-001", "q"),
            ("GX-TYPE-001", "91"),
            ("GX-TYPE-001", "16"),
            ("GX-BIND-004", "i"),
            ("GX-BIND-001", "zz"),
        ],
    );
}

#[test]
fn diagnostic_details() {
    let first = |stages: &str| run(&format!("from d {stages}")).unwrap_err().remove(0);

    let range = first("|> derive x = h3(point(f, g), 16)");
    let expected = json!({"type": "integer", "min": 0, "max": 15});
    assert_eq!(range.expected, Some(expected));
    assert_eq!(range.actual, Some(json!({"value": 16})));

    let nullable = first("|> derive x = point(fn, g)");
    let actual = json!({"nullable": true, "type": "Float64?"});
    assert_eq!(nullable.actual, Some(actual));
    assert!(nullable.hint.unwrap().contains("drops the rows"));

    let unknown = first("|> select i, s |> sort q");
    let expected = json!({"fields": ["i", "s"], "count": 2});
    assert_eq!(unknown.expected, Some(expected));
    assert_eq!(unknown.actual, Some(json!({"field": "q"})));
}

#[test]
fn typed_program_of_the_first_run() {
    let program = typed(
        "|> filter is_present(fn) and is_present(gn)
         |> derive position = point(lat: gn, lon: fn)
         |> derive cell = h3(position, resolution: 2)
         |> summarize events = count() by cell
         |> sort cell, events desc",
    );
    assert_eq!(program.dataset, "d");
    assert_eq!(program.scan.len(), 9);
    let name = |id| program.field(id).name.as_str();

    // Arguments follow the registry and not the source.
    let ExprKind::Call { args, .. } = &derived(&program, 1).kind else {
        panic!();
    };
    let fields = args.iter().map(|argument| match argument.kind {
        ExprKind::Field(id) => (name(id), argument.ty.nullable),
        _ => panic!(),
    });
    assert_eq!(fields.collect::<Vec<_>>(), [("fn", false), ("gn", false)]);

    let Operation::Summarize { keys, aggregates } = &program.stages[3].operation else {
        panic!();
    };
    assert_eq!(name(keys[0]), "cell");
    assert_eq!(name(aggregates[0].field), "events");

    let Operation::Sort(keys) = &program.stages[4].operation else {
        panic!();
    };
    let keys: Vec<_> = keys.iter().map(|k| (name(k.field), k.direction)).collect();
    assert_eq!(
        keys,
        [
            ("cell", SortDirection::Asc),
            ("events", SortDirection::Desc)
        ]
    );
}

#[test]
fn arithmetic_applies_from_left_to_right() {
    let program = typed("|> derive x = 1 + 2 + (f - g) * 3 |> derive y = (f + g) * f");
    // The integers before the first float are one constant.
    let ExprKind::Arithmetic { first, rest } = &derived(&program, 0).kind else {
        panic!();
    };
    assert_eq!((&first.kind, rest.len()), (&ExprKind::Float(3.0), 1));
    let ExprKind::Arithmetic { rest, .. } = &rest[0].1.kind else {
        panic!();
    };
    assert_eq!(rest[1].1.kind, ExprKind::Float(3.0));
    let ExprKind::Arithmetic { rest, .. } = &derived(&program, 1).kind else {
        panic!();
    };
    assert_eq!(rest.len(), 2);
}

/// The limit of the parser tests, far below the 8 MiB of a usual main thread.
fn on_small_stack(work: impl FnOnce() + Send + 'static) {
    let builder = std::thread::Builder::new().stack_size(3 << 19);
    builder.spawn(work).unwrap().join().unwrap();
}

#[test]
fn the_deepest_program_does_not_overflow_the_stack() {
    on_small_stack(|| {
        let nested =
            |open: &str, core: &str| format!("{}{core}{}", open.repeat(128), ")".repeat(128));
        typed(&format!("|> derive x = {}", nested("(", "i")));
        typed(&format!("|> derive x = {}", nested("is_present(", "i")));
        typed(&format!(
            "|> filter {} |> derive x = point(fn, g)",
            nested("b and (", "b) and (is_present(fn)")
                .replacen("b and (", "", 1)
                .replacen("))", ")", 1)
        ));
        // Every precedence level adds a node at every nesting level.
        for paren in ["(", "is_present(", "is_present(value:", "h3(", "unknown("] {
            let level = format!("b or b and not 1 < 1 + 1 * -{paren}");
            let source = format!("from d |> filter {}", nested(&level, "i"));
            // The minus applies to a Bool in most of these.
            let _ = run(&source);
        }
    });
}

#[test]
fn large_programs_finish() {
    let count = 100_000;
    typed(&format!("|> derive x = i{}", " + i".repeat(count)));
    typed(&format!("|> derive x = 0{}", " + 1".repeat(count)));
    typed(&format!(
        "|> filter b{}",
        " and is_present(fn)".repeat(count)
    ));
    let derives: String = (0..count).map(|n| format!("|> derive x{n} = i ")).collect();
    assert_eq!(typed(&derives).output.len(), count + 9);
    // Each error names only a few of the 100,000 fields.
    let wide = format!("from d {derives} |> select i{}", ", q".repeat(count));
    assert_eq!(run(&wide).unwrap_err().len(), count);
    let unknown = format!("from d {derives} |> filter q{}", " and q".repeat(count));
    assert_eq!(run(&unknown).unwrap_err().len(), count + 1);
}

/// Random programs never panic, and a rejected one always says why.
#[test]
fn random_programs_keep_the_invariants() {
    let mut state = 1_u64;
    let mut pick = |bound: usize| {
        // A linear congruential generator with Knuth's MMIX constants.
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as usize % bound
    };
    fn expression(pick: &mut impl FnMut(usize) -> usize, depth: usize) -> String {
        const LEAVES: [&str; 14] = [
            "b", "i", "f", "g", "s", "bn", "in", "fn", "gn", "x", "2", "1.5", "true", "\"t\"",
        ];
        if depth == 0 {
            return LEAVES[pick(LEAVES.len())].to_owned();
        }
        let choice = pick(12);
        let mut next = || expression(pick, depth - 1);
        match choice {
            0 => format!("(not {})", next()),
            1 => format!("(-{})", next()),
            2 => format!("({} and {})", next(), next()),
            3 => format!("({} or {})", next(), next()),
            4 => format!("({} < {})", next(), next()),
            5 => format!("({} + {} * {})", next(), next(), next()),
            6 => format!("({} / {})", next(), next()),
            7 => format!("is_present({})", next()),
            8 => format!("point({}, lat: {})", next(), next()),
            9 => format!("h3({}, {})", next(), next()),
            10 => "count()".to_owned(),
            _ => next(),
        }
    }
    let (mut accepted, mut rejected) = (0, 0);
    for _ in 0..20_000 {
        let mut source = "from d".to_owned();
        for _ in 0..=pick(4) {
            let depth = pick(3);
            let value = expression(&mut pick, depth);
            let names = ["i", "f", "fn", "x", "y"];
            let (one, two) = (names[pick(5)], names[pick(5)]);
            source += &match pick(6) {
                0 => format!(" |> filter {value}"),
                1 => format!(" |> derive {one} = {value}"),
                2 => format!(" |> derive x = {value}"),
                3 => format!(" |> select {one}, {two}"),
                4 => format!(" |> summarize {one} = count() by {two}"),
                _ => format!(" |> sort {one}, {two}"),
            };
        }
        if run(&source).is_ok() {
            accepted += 1;
        } else {
            assert!(!errors_in(&source).is_empty(), "{source}");
            rejected += 1;
        }
    }
    assert!(accepted > 1000 && rejected > 1000, "{accepted} {rejected}");
}

#[test]
fn every_documented_example_type_checks() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let fixture = load(&root.join("fixtures/first-run/geox.toml")).unwrap();
    let mobility = load(&root.join("fixtures/mobility-utc/geox.toml")).unwrap();
    for builtin in BUILTINS {
        for example in builtin.examples {
            let program = parse(example, "t.geox").unwrap();
            let manifest = match builtin.id {
                BuiltinId::UtcWindow => &mobility,
                BuiltinId::PlanarArea | BuiltinId::SphericalArea => &MANIFEST,
                _ => &fixture,
            };
            let result = check(&program, manifest, "t.geox");
            assert!(result.is_ok(), "{}: {result:?}", builtin.name);
        }
    }
}

#[test]
fn distance_rejects_wrong_crs_and_implicit_conversions() {
    let setup = "|> derive p = point(f, g) |> derive q = web_mercator(p)
                 |> derive arc = great_circle_distance(end: p, start: p)
                 |> derive map = planar_distance(q, q)";
    assert_eq!(
        output(&format!("{setup} |> select arc, map")),
        "arc: SphericalDistance<m>, map: ProjectedDistance<m>"
    );
    typed(&format!("{setup} |> filter arc == arc and map >= map"));
    for (stage, span) in [
        ("derive x = planar_distance(p, q)", "p"),
        ("derive x = great_circle_distance(p, q)", "q"),
        ("derive x = great_circle_distance(p, f)", "f"),
        ("derive x = point(map, 0)", "map"),
        ("filter arc == map", "arc == map"),
        ("filter arc > 1", "arc > 1"),
        (
            "filter map == h3_area(h3(p, 2))",
            "map == h3_area(h3(p, 2))",
        ),
        ("derive x = arc * 2", "arc"),
    ] {
        assert_errors(&format!("{setup} |> {stage}"), &[("GX-TYPE-003", span)]);
    }
}

#[test]
fn h3_parent_requires_a_coarser_or_equal_static_level() {
    assert_eq!(
        type_of("h3_parent(resolution: 1 + 1, cell: h3(point(f, g), 2))"),
        "H3Cell<2>"
    );
    assert_eq!(
        type_of("h3_parent(h3_parent(h3(point(f, g), 15), 4), 0)"),
        "H3Cell<0>"
    );
    for (argument, code) in [
        ("3", "GX-TYPE-001"),
        ("-1", "GX-TYPE-001"),
        ("i", "GX-TYPE-004"),
        ("2.0", "GX-TYPE-003"),
    ] {
        assert_errors(
            &format!("|> derive x = h3_parent(h3(point(f, g), 2), {argument})"),
            &[(code, argument)],
        );
    }
}

#[test]
fn h3_measurement_and_boundary_are_distinct_from_scalars() {
    let cell = "|> derive c = h3(point(f, g), 2)";
    assert_eq!(
        output(&format!(
            "{cell} |> derive a = h3_area(c) |> derive r = h3_boundary(c) |> select a, r"
        )),
        "a: Area<m²>, r: H3Boundary<OGC:CRS84>"
    );
    for (stage, span) in [
        ("derive a = h3_area(f)", "f"),
        ("derive r = h3_boundary(s)", "s"),
        ("derive p = h3_parent(f, 0)", "f"),
        ("filter h3_area(c) > f", "h3_area(c) > f"),
        ("derive r = h3_boundary(c) |> sort r", "r"),
        (
            "derive r = h3_boundary(c) |> summarize n = count() by r",
            "r",
        ),
        ("derive r = h3_boundary(c) |> filter r == r", "r == r"),
        ("derive a = point(h3_area(c), 0)", "h3_area(c)"),
    ] {
        assert_errors(&format!("{cell} |> {stage}"), &[("GX-TYPE-003", span)]);
    }
}

#[test]
fn web_mercator_checks_latitude_and_preserves_crs_boundaries() {
    for lat in ["85.0511287798066", "-85.0511287798066", "g"] {
        assert_eq!(
            type_of(&format!(
                "web_mercator(position: point(lat: {lat}, lon: 180))"
            )),
            "Point<EPSG:3857>"
        );
    }
    for lat in ["85.05112877980662", "-85.05112877980662", "86", "-45 * 2"] {
        assert_errors(
            &format!("|> derive p = web_mercator(point(lat: {lat}, lon: f))"),
            &[("GX-TYPE-001", lat)],
        );
    }
    for (stage, span) in [
        ("derive cell = h3(p, 1)", "p"),
        ("derive q = web_mercator(p)", "p"),
        ("derive q = p == p", "p == p"),
        ("derive q = p == point(f, g)", "p == point(f, g)"),
        ("sort p", "p"),
        ("summarize n = count() by p", "p"),
    ] {
        assert_errors(
            &format!("|> derive p = web_mercator(point(f, g)) |> {stage}"),
            &[("GX-TYPE-003", span)],
        );
    }
    assert_errors(
        "|> derive p = web_mercator(point(fn, g))",
        &[("GX-TYPE-002", "fn")],
    );
}

#[test]
fn inverse_web_mercator_requires_projected_coordinates() {
    assert_eq!(
        type_of("inverse_web_mercator(web_mercator(point(f, g)))"),
        "Point<OGC:CRS84>"
    );
    assert_errors(
        "|> derive p = inverse_web_mercator(point(f, g))",
        &[("GX-TYPE-003", "point(f, g)")],
    );
}

#[test]
fn nested_projection_work_is_bounded_and_can_be_split_into_fields() {
    let mut expression = "point(f, g)".to_owned();
    for level in 1..=5 {
        expression = if level % 2 == 1 {
            format!("web_mercator({expression})")
        } else {
            format!("inverse_web_mercator({expression})")
        };
        if level <= 4 {
            let expected = if level % 2 == 1 {
                "Point<EPSG:3857>"
            } else {
                "Point<OGC:CRS84>"
            };
            assert_eq!(type_of(&expression), expected);
        } else {
            assert_errors(
                &format!("|> derive p = {expression}"),
                &[("GX-TYPE-001", &expression)],
            );
        }
    }
    assert!(run("from d |> derive a1 = web_mercator(point(f, g)) \
        |> derive a2 = inverse_web_mercator(a1) |> derive a3 = web_mercator(a2) \
        |> derive a4 = inverse_web_mercator(a3) |> derive a5 = web_mercator(a4)")
    .is_ok());
}

#[test]
fn spatial_join_requires_projected_fields_and_bounded_literal_zones() {
    let prefix = "from d |> derive geo = point(0, 0) |> derive p = web_mercator(geo)";
    let pair = r#""A", "[[[0,0],[1,0],[0,1],[0,0]]]""#;
    let valid = format!("|> spatial_join zone = within(p, zones_3857({pair}))");
    let original = format!("{prefix} {valid}");
    let result = run(&original).unwrap();
    assert_eq!(result.output.last().unwrap().ty.to_string(), "String");
    for invalid in [
        valid.replace("within(p", "within(geo"),
        valid.replace("within(p", "covers(p"),
        valid.replace("zones_3857", "zones_4326"),
        valid.replace(pair, ""),
        valid.replace(pair, &vec![pair; 65].join(", ")),
        valid.replace("1,0", "21000000,0"),
        valid.replace("1,0", "1,0,0"),
        valid.replace("0,1],[0,0", "0,1],[1,0"),
        valid.replace("\"A\"", "s"),
        format!("{valid} {valid}"),
        format!("|> summarize n = count() by i {valid}"),
    ] {
        let source = format!("{prefix} {invalid}");
        assert_eq!(errors_in(&source)[0].0, "GX-TYPE-003", "{invalid}");
    }
    let collision = original.replace("zone =", "p =");
    assert_eq!(errors_in(&collision)[0], ("GX-BIND-004", "p"));
    let unknown = original.replace("within(p", "within(missing");
    assert_eq!(errors_in(&unknown)[0], ("GX-BIND-001", "missing"));
}

#[test]
fn polygon_area_requires_the_declared_crs_and_distinct_units() {
    let query = "from parcels |> derive a = spherical_area(geometry: parts) |> derive b = planar_area(map_parts)";
    assert!(run(query).is_ok());
    for (expr, span) in [
        ("planar_area(parts)", "parts"),
        ("spherical_area(map_shape)", "map_shape"),
        ("spherical_area(point(0, 0))", "point(0, 0)"),
        (
            "planar_area(web_mercator(point(1, 2)))",
            "web_mercator(point(1, 2))",
        ),
        ("a == b", "a == b"),
        (
            "a == h3_area(h3(point(0, 0), 2))",
            "a == h3_area(h3(point(0, 0), 2))",
        ),
        ("b == 0", "b == 0"),
    ] {
        assert_eq!(
            errors_in(&format!("{query} |> derive c = {expr}")),
            [("GX-TYPE-003", span)]
        );
    }
}

#[test]
fn utc_window_uses_distinct_instants_and_checked_whole_hours() {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("utc");
    fs::create_dir_all(&path).unwrap();
    let file = path.join("geox.toml");
    fs::write(
        &file,
        include_str!("../../fixtures/mobility-utc/geox.toml").replace(
            "event_id = \"String\"",
            "hours = \"Int64\"\noption = \"Timestamp<UTC,ms>?\"",
        ),
    )
    .unwrap();
    let manifest = load(&file).unwrap();
    let compile = |stages: &str| {
        let source = format!("from events |> {stages}");
        check(&parse(&source, "t").unwrap(), &manifest, "t")
    };
    for (expr, code) in [
        ("utc_window(timestamp, 0)", "GX-TYPE-001"),
        ("utc_window(timestamp, -1)", "GX-TYPE-001"),
        ("utc_window(timestamp, 2562047788016)", "GX-TYPE-001"),
        ("utc_window(option, 1)", "GX-TYPE-002"),
        ("utc_window(timestamp, 1.0)", "GX-TYPE-003"),
        ("utc_window(hours, 1)", "GX-TYPE-003"),
        ("utc_window(\"1970-01-01T00:00:00Z\", 1)", "GX-TYPE-003"),
        ("timestamp == 0", "GX-TYPE-003"),
        ("timestamp + 1", "GX-TYPE-003"),
        ("utc_window(timestamp, hours)", "GX-TYPE-004"),
        (
            "utc_window(timestamp, 9223372036854775807 + 1)",
            "GX-TYPE-007",
        ),
    ] {
        let errors = compile(&format!("derive value = {expr}")).unwrap_err();
        assert_eq!(errors[0].code.as_str(), code, "{expr}");
    }
    let program = compile(
        "filter is_present(option) |> filter option >= timestamp
         |> derive w = utc_window(hours: 2562047788014 + 1, timestamp: option)
         |> summarize n = count() by w |> sort w",
    )
    .unwrap();
    assert_eq!(program.output[0].ty.to_string(), "Timestamp<UTC,ms>");
}
