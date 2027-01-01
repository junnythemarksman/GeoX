//! The logical IR, its semantic hash and `geox plan`, against spec/plan.md and
//! spec/schemas/ir-v5.json.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::process::Command;

use geox::diagnostics::Diagnostic;
use geox::ir::{lower, Ir};
use geox::manifest::{load, Manifest};
use geox::registry::BUILTINS;
use geox::semantics::check;
use geox::syntax::parser::{parse, MAX_NESTING};
use serde_json::{json, Value};

use crate::cli::{fresh_directory, project_without_data};

const FIXTURE: &str = include_str!("../../fixtures/first-run/main.geox");

/// Fields ending in `n` are nullable.
pub const SCHEMA: &str = "b = \"Bool\"\ni = \"Int64\"\nf = \"Float64\"\ns = \"String\"\n\
                      bn = \"Bool?\"\nin = \"Int64?\"\nfn = \"Float64?\"\nsn = \"String?\"\n";

pub fn manifest_text(schema: &str) -> String {
    format!(
        "[project]\nname = \"test\"\nlanguage = \"0.1\"\n\
         [datasets.d]\npath = \"absent.csv\"\nformat = \"csv\"\n\
         [datasets.d.schema]\n{schema}\
         [policy]\nread_roots = [\".\"]\nwrite_roots = []\nnetwork = false\n\
         max_input_bytes = 1\nmax_output_rows = 1\ntimeout_ms = 1\n"
    )
}

/// `name` keeps tests that run at the same time apart.
pub fn manifest(name: &str, text: &str) -> Manifest {
    let path = fresh_directory(name).join("geox.toml");
    fs::write(&path, text).unwrap();
    load(&path).unwrap()
}

fn try_lower(manifest: &Manifest, source: &str) -> Result<Ir, Vec<Diagnostic>> {
    let syntax = parse(source, "t.geox").unwrap_or_else(|e| panic!("{source}: {e:?}"));
    let program = check(&syntax, manifest, "t.geox").unwrap_or_else(|e| panic!("{source}: {e:?}"));
    lower(&program, manifest, "t.geox")
}

pub fn ir(manifest: &Manifest, source: &str) -> Ir {
    try_lower(manifest, source).unwrap()
}

fn plan(directory: &Path, args: &[&str]) -> (Option<i32>, Value) {
    let output = Command::new(env!("CARGO_BIN_EXE_geox"))
        .args(["--json", "plan"])
        .args(args)
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(output.stderr.is_empty());
    let report = serde_json::from_slice(&output.stdout).unwrap();
    (output.status.code(), report)
}

// The JSON form.

fn schema() -> Value {
    serde_json::from_str(include_str!("../../spec/schemas/ir-v5.json")).unwrap()
}

/// Checks `value` against the JSON Schema keywords that ir-v5.json uses. Any
/// other keyword panics.
pub(super) fn validate(root: &Value, rule: &Value, value: &Value) -> Result<(), String> {
    let rule = rule.as_object().unwrap();
    // The type comes first, because the other keywords assume it.
    if let Some(ty) = rule.get("type") {
        let valid = match ty {
            Value::Array(types) => types.iter().any(|ty| has_type(value, ty)),
            ty => has_type(value, ty),
        };
        if !valid {
            return Err(format!("the type is not {ty}: {value}"));
        }
    }
    if let Some(condition) = rule.get("if") {
        let branch = if validate(root, condition, value).is_ok() {
            "then"
        } else {
            "else"
        };
        if let Some(selected) = rule.get(branch) {
            validate(root, selected, value)?;
        }
    }
    for (keyword, expected) in rule {
        let valid = match keyword.as_str() {
            "$schema" | "$defs" | "title" | "description" | "type" | "if" | "then" | "else" => true,
            "$ref" => {
                let pointer = expected.as_str().unwrap().strip_prefix('#').unwrap();
                validate(root, root.pointer(pointer).unwrap(), value)?;
                true
            }
            "const" => value == expected,
            "enum" => expected.as_array().unwrap().contains(value),
            "minimum" => value.as_i64().unwrap() >= expected.as_i64().unwrap(),
            "minItems" => value.as_array().unwrap().len() as u64 >= expected.as_u64().unwrap(),
            "maxItems" => value.as_array().unwrap().len() as u64 <= expected.as_u64().unwrap(),
            "minLength" => {
                value.as_str().unwrap().chars().count() as u64 >= expected.as_u64().unwrap()
            }
            "maxLength" => {
                value.as_str().unwrap().chars().count() as u64 <= expected.as_u64().unwrap()
            }
            "uniqueItems" => {
                let items = value.as_array().unwrap();
                !expected.as_bool().unwrap()
                    || items
                        .iter()
                        .enumerate()
                        .all(|(i, item)| !items[..i].contains(item))
            }
            "pattern" => matches(expected.as_str().unwrap(), value.as_str().unwrap()),
            "required" => {
                let keys = expected.as_array().unwrap();
                keys.iter()
                    .all(|key| value.get(key.as_str().unwrap()).is_some())
            }
            "properties" => {
                for (key, rule) in expected.as_object().unwrap() {
                    if let Some(value) = value.get(key) {
                        validate(root, rule, value).map_err(|error| format!("{key}: {error}"))?;
                    }
                }
                true
            }
            "items" => {
                for value in value.as_array().unwrap() {
                    validate(root, expected, value)?;
                }
                true
            }
            "allOf" => {
                for rule in expected.as_array().unwrap() {
                    validate(root, rule, value)?;
                }
                true
            }
            "not" => validate(root, expected, value).is_err(),
            "oneOf" | "anyOf" => {
                let rules = expected.as_array().unwrap();
                let results = rules.iter().map(|rule| validate(root, rule, value));
                let errors: Vec<String> = results.filter_map(Result::err).collect();
                if (keyword == "oneOf" && errors.len() + 1 != rules.len())
                    || (keyword == "anyOf" && errors.len() == rules.len())
                {
                    return Err(format!("no valid match for {keyword}: {errors:?}"));
                }
                true
            }
            other => panic!("unknown keyword {other}"),
        };
        if !valid {
            return Err(format!("{keyword} {expected} does not hold for {value}"));
        }
    }
    Ok(())
}

fn has_type(value: &Value, ty: &Value) -> bool {
    match ty.as_str().unwrap() {
        "null" => value.is_null(),
        "boolean" => value.is_boolean(),
        "integer" => value.is_i64() || value.is_u64(),
        "number" => value.is_number(),
        "string" => value.is_string(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        other => panic!("unknown type {other}"),
    }
}

/// The patterns of the schema, written out to avoid a dependency.
fn matches(pattern: &str, text: &str) -> bool {
    let numbered = |prefix| {
        let digits = text.strip_prefix(prefix).unwrap_or("");
        digits
            .parse::<usize>()
            .is_ok_and(|n| n > 0 && n.to_string() == digits)
    };
    match pattern {
        "^n[1-9][0-9]*$" => numbered("n"),
        "^f[1-9][0-9]*$" => numbered("f"),
        "^sha256:[0-9a-f]{64}$" => text.strip_prefix("sha256:").is_some_and(|digits| {
            digits.len() == 64
                && digits
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        }),
        "^(Bool|Int64|Float64|String|Timestamp<UTC,ms>|Point<OGC:CRS84>|Point<EPSG:3857>|Polygon<OGC:CRS84>|Polygon<EPSG:3857>|MultiPolygon<OGC:CRS84>|MultiPolygon<EPSG:3857>|H3Boundary<OGC:CRS84>|Area<m²>|ProjectedArea<m²>|SphericalArea<m²>|ProjectedDistance<m>|SphericalDistance<m>|H3Cell<([0-9]|1[0-5])>)$" => {
            let scalars = ["Bool", "Int64", "Float64", "String", "Timestamp<UTC,ms>", "Point<OGC:CRS84>", "Point<EPSG:3857>", "Polygon<OGC:CRS84>", "Polygon<EPSG:3857>", "MultiPolygon<OGC:CRS84>", "MultiPolygon<EPSG:3857>", "H3Boundary<OGC:CRS84>", "Area<m²>", "ProjectedArea<m²>", "SphericalArea<m²>", "ProjectedDistance<m>", "SphericalDistance<m>"];
            scalars.contains(&text) || (0..=15).any(|r| text == format!("H3Cell<{r}>"))
        }
        other => panic!("unknown pattern {other}"),
    }
}

#[track_caller]
fn assert_valid(ir: &Ir) {
    let schema = schema();
    let json = serde_json::to_value(ir).unwrap();
    validate(&schema, &schema, &json).unwrap_or_else(|error| panic!("{error}\n{json}"));
}

#[test]
fn spatial_alpha_nodes_and_types_match_the_current_ir_schema() {
    let manifest = manifest("spatial-alpha-schema", &manifest_text(SCHEMA));
    let source = r#"from d
        |> derive p = web_mercator(point(i, f))
        |> spatial_join zone = within(p, zones_3857("zone", "[[[0,0],[10,0],[0,10],[0,0]]]"))
        |> derive geographic = inverse_web_mercator(p)
        |> derive projected = planar_distance(p, p)
        |> derive arc = great_circle_distance(geographic, point(12, 36))
        |> derive cell = h3(geographic, 2)
        |> derive parent = h3_parent(cell, 1)
        |> derive boundary = h3_boundary(cell)
        |> derive area = h3_area(cell)"#;
    assert_valid(&ir(&manifest, source));
}

#[test]
fn file_backed_join_matches_the_current_ir_schema() {
    let text = manifest_text(SCHEMA).replace(
        "[policy]",
        "[datasets.zones]\npath = 'zones.csv'\nformat = 'csv'\n[datasets.zones.schema]\nlabel = 'String'\ncoordinates = 'String'\n[policy]",
    );
    let manifest = manifest("file-join-schema", &text);
    let program = ir(&manifest, "from d |> derive p = web_mercator(point(i, f)) |> spatial_join zone = within(p, zones_3857(zones))");
    assert_valid(&program);
}

#[test]
fn geometry_metadata_schemas_require_matching_kind_crs_axes_and_units() {
    let ir = schema();
    let run: Value = serde_json::from_str(include_str!("../../spec/schemas/run-v4.json")).unwrap();
    for (root, pointer) in [(&ir, "/$defs/output/items"), (&run, "/$defs/fields/items")] {
        let rule = root.pointer(pointer).unwrap();
        for (kind, crs, axes, unit) in [
            (
                "Point",
                "OGC:CRS84",
                json!(["longitude", "latitude"]),
                "degree",
            ),
            (
                "Polygon",
                "OGC:CRS84",
                json!(["longitude", "latitude"]),
                "degree",
            ),
            (
                "MultiPolygon",
                "OGC:CRS84",
                json!(["longitude", "latitude"]),
                "degree",
            ),
            (
                "Point",
                "EPSG:3857",
                json!(["easting", "northing"]),
                "metre",
            ),
            (
                "Polygon",
                "EPSG:3857",
                json!(["easting", "northing"]),
                "metre",
            ),
            (
                "MultiPolygon",
                "EPSG:3857",
                json!(["easting", "northing"]),
                "metre",
            ),
        ] {
            let field = json!({"id":"f1", "name":"shape", "type":format!("{kind}<{crs}>"), "nullable":false,
                "geometry":{"kind":kind,"crs":crs,"axes":axes,"unit":unit,"dimensions":2,"edges":"planar"}});
            assert!(validate(root, rule, &field).is_ok(), "{field}");
            let mut missing = field.clone();
            missing.as_object_mut().unwrap().remove("geometry");
            assert!(validate(root, rule, &missing).is_err(), "{missing}");
            let mut wrong_kind = field.clone();
            wrong_kind["geometry"]["kind"] =
                json!(if kind == "Point" { "Polygon" } else { "Point" });
            assert!(validate(root, rule, &wrong_kind).is_err(), "{wrong_kind}");
            let mut wrong_axis = field.clone();
            wrong_axis["geometry"]["axes"] = json!(["latitude", "longitude"]);
            assert!(validate(root, rule, &wrong_axis).is_err(), "{wrong_axis}");
            let mut wrong_crs = field.clone();
            wrong_crs["type"] = json!(format!(
                "{kind}<{}>",
                if crs == "EPSG:3857" {
                    "OGC:CRS84"
                } else {
                    "EPSG:3857"
                }
            ));
            assert!(validate(root, rule, &wrong_crs).is_err(), "{wrong_crs}");
        }
        let scalar = json!({"id":"f1","name":"n","type":"Int64","nullable":false,
            "geometry":{"kind":"Point","crs":"OGC:CRS84","axes":["longitude","latitude"],"unit":"degree","dimensions":2,"edges":"planar"}});
        assert!(validate(root, rule, &scalar).is_err(), "{scalar}");
    }
}

/// The nodes of the fixture as roadmap section 5.3 and spec/first-run.md ask
/// for them, without the data.
#[test]
fn the_first_run_plan() {
    let directory = project_without_data("plan-first-run");
    let (status, report) = plan(&directory, &["main.geox"]);
    assert_eq!(status, Some(0), "{report}");
    assert_eq!(report["ok"], true);
    assert_eq!(report["diagnostics"], json!([]));
    let plan_field = &report["plan"];
    let schema = schema();
    validate(&schema, &schema["$defs"]["plan"], plan_field).unwrap();

    let nodes = plan_field["ir"]["nodes"].as_array().unwrap();
    let summary: Vec<_> = nodes
        .iter()
        .map(|node| {
            let output = node["output"].as_array().unwrap().iter().map(|field| {
                let mark = if field["nullable"] == true { "?" } else { "" };
                let text = |key: &str| field[key].as_str().unwrap().to_owned();
                format!("{} {}: {}{mark}", text("id"), text("name"), text("type"))
            });
            let offset = |key: &str| node["span"][key].as_u64().unwrap() as usize;
            let source = FIXTURE[offset("start")..offset("end")].to_owned();
            assert_eq!(node["unspecified"], json!([]));
            (
                node["op"].as_str().unwrap(),
                node["effects"][0].as_str().unwrap(),
                source,
                output.collect::<Vec<_>>().join(", "),
            )
        })
        .collect();
    let row = "f1 lon: Float64, f2 lat: Float64";
    let point = format!("{row}, f3 position: Point<OGC:CRS84>");
    let groups = "f4 cell: H3Cell<2>, f5 events: Int64";
    let expected = [
        (
            "scan",
            "dataset_read",
            "f1 lon: Float64?, f2 lat: Float64?".to_owned(),
        ),
        ("filter", "compute", row.to_owned()),
        ("derive", "compute", point.clone()),
        ("derive", "compute", format!("{point}, f4 cell: H3Cell<2>")),
        ("aggregate", "compute", groups.to_owned()),
        ("sort", "compute", groups.to_owned()),
    ];
    let mut stages = FIXTURE.trim_end().split("\n|> ");
    let first = stages.next().unwrap().strip_prefix("from ").unwrap();
    let sources = std::iter::once(first).chain(stages);
    let expected: Vec<_> = expected
        .into_iter()
        .zip(sources)
        .map(|((op, effect, output), source)| (op, effect, source.to_owned(), output))
        .collect();
    assert_eq!(summary, expected);

    assert_eq!(nodes[2]["value"]["function"], "point");
    let ranges: Vec<&Value> = nodes[2]["value"]["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|argument| &argument["runtime_range"])
        .collect();
    assert_eq!(
        ranges,
        [
            &json!({"min": -180, "max": 180}),
            &json!({"min": -90, "max": 90})
        ]
    );
    assert_eq!(nodes[3]["value"]["function"], "h3");
    assert_eq!(nodes[3]["value"]["args"][1]["value"]["value"], 2);
    assert_eq!(nodes[4]["aggregates"][0]["value"]["function"], "count_rows");
    assert_eq!(nodes[5]["keys"][0]["direction"], "asc");

    assert_eq!(plan_field["effects"], json!(["dataset_read", "compute"]));
    assert_eq!(
        plan_field["requested_policy"],
        json!({
            "granted": false,
            "read_roots": ["."],
            "write_roots": ["out"],
            "network": false,
            "max_input_bytes": 10_485_760,
            "max_output_rows": 10_000,
            "timeout_ms": 10_000
        })
    );
    // The report must not reveal where the project is.
    assert!(!report.to_string().contains(directory.to_str().unwrap()));
}

#[test]
fn every_kind_of_node_and_expression_matches_the_schema() {
    let manifest = manifest("plan-schema", &manifest_text(SCHEMA));
    let source = "from d \
        |> filter b and not (bn or s != \"a\\n\u{7dc0}\") or f < -1.5e300 and i >= -in \
        |> filter i <= 9223372036854775807 and f > 1 and f == 0.1 and true \
        |> derive x = (f + 1) * f - 2.0 / f \
        |> derive p = point(1, lat: x) \
        |> derive c = h3(p, 15) \
        |> select c, x, sn, i \
        |> summarize n = count(), m = count() by c, sn \
        |> sort n desc, c asc, sn";
    let ir = ir(&manifest, source);
    assert_valid(&ir);
    let text = serde_json::to_string(&ir).unwrap();
    let kinds = [
        "literal",
        "field",
        "call",
        "negate",
        "not",
        "compare",
        "and",
        "or",
        "arithmetic",
    ];
    let nodes = ["scan", "filter", "derive", "select", "aggregate", "sort"];
    for op in kinds.iter().chain(&nodes) {
        assert!(text.contains(&format!("\"op\":\"{op}\"")), "{op}");
    }
    // A literal coordinate is already checked, and a computed one is not.
    let args = &serde_json::to_value(&ir).unwrap()["nodes"][4]["value"]["args"];
    assert_eq!(args[0]["runtime_range"], Value::Null);
    assert_eq!(args[1]["runtime_range"], json!({"min": -90, "max": 90}));
}

#[test]
fn the_schema_lists_every_function() {
    let schema = schema();
    let listed = &schema["$defs"]["call"]["properties"]["function"]["enum"];
    let functions: Vec<&str> = BUILTINS.iter().map(|b| b.operator_id).collect();
    assert_eq!(listed, &json!(functions));
}

#[test]
fn field_ids_outlive_names() {
    let manifest = manifest(
        "plan-ids",
        &manifest_text("i = \"Int64\"\nf = \"Float64\"\n"),
    );
    let ir = ir(&manifest, "from d |> select i |> derive f = i |> sort f");
    let last = serde_json::to_value(ir.nodes.last().unwrap()).unwrap();
    assert_eq!(last["output"][0]["id"], "f1");
    assert_eq!(last["output"][1]["id"], "f3");
    assert_eq!(last["keys"][0]["field"], json!({"id": "f3", "name": "f"}));
}

#[test]
fn open_semantics_are_listed_and_not_chosen() {
    let manifest = manifest("plan-open", &manifest_text(SCHEMA));
    let mut seen = BTreeSet::new();
    for (stages, expected) in [
        ("filter b and i == 1", &[][..]),
        ("filter is_present(in)", &[]),
        // A nullable field alone leaves nothing open, since a filter drops null.
        ("filter bn", &[]),
        ("filter not bn", &["null_operand"]),
        ("filter bn or b", &["null_operand"]),
        ("filter in == 1", &["null_operand"]),
        ("derive x = i * 2", &["integer_overflow"]),
        ("derive x = -i", &["integer_overflow"]),
        ("derive x = 2 * 3", &[]),
        ("derive x = -in", &["null_operand", "integer_overflow"]),
        ("derive x = f / 0.0", &["float_non_finite"]),
        ("derive x = -f", &[]),
        ("filter f == 1", &[]),
        ("derive x = not (f < -f or f != 0.0)", &[]),
        ("filter fn >= 1", &["null_operand"]),
        ("filter is_present(fn) and fn < 1", &["null_operand"]),
        ("filter is_present(fn) |> filter fn < 1", &[]),
        ("filter f / 2 >= 1", &["float_non_finite"]),
        ("filter s < \"a\"", &[]),
        ("filter b > false", &[]),
        ("filter sn >= \"a\"", &["null_operand"]),
        ("filter s == \"a\"", &[]),
        // Nested operators count too.
        ("filter not (is_present(i + 1))", &["integer_overflow"]),
        ("summarize n = count() by s", &[]),
        ("summarize n = count() by sn", &["null_group_key"]),
        ("summarize n = count() by f", &["nan_comparison"]),
        ("sort i", &["sort_ties"]),
        ("sort in desc", &["null_placement", "sort_ties"]),
        ("sort f", &["nan_comparison", "sort_ties"]),
        ("sort sn", &["null_placement", "sort_ties"]),
        ("select s, b, i |> sort i desc, s, b", &[]),
        ("select s, b, i |> sort i, b", &["sort_ties"]),
        ("select sn |> sort sn", &["null_placement", "sort_ties"]),
        ("filter is_present(sn) |> select sn |> sort sn", &[]),
        ("select f |> sort f", &["nan_comparison", "sort_ties"]),
        ("filter is_present(in) |> sort in", &["sort_ties"]),
        // The group keys tell the rows apart, unless their grouping is open.
        ("summarize n = count() by i, b |> sort n, b, i", &[]),
        ("summarize n = count() by s, b |> sort b, s", &[]),
        ("summarize n = count() by i, b |> sort i", &["sort_ties"]),
        (
            "summarize n = count() by in |> sort in",
            &["null_placement", "sort_ties"],
        ),
        ("sort i |> filter b", &["order_after_sort"]),
        ("sort i |> derive x = 1", &["order_after_sort"]),
        ("sort i |> select i", &["order_after_sort"]),
        ("sort i |> summarize n = count() by i |> select n", &[]),
    ] {
        let ir = ir(&manifest, &format!("from d |> {stages}"));
        assert_valid(&ir);
        let open = &ir.nodes.last().unwrap().unspecified;
        let open: Vec<&str> = open.iter().map(|point| point.name()).collect();
        assert_eq!(open, expected, "{stages}");
        seen.extend(open);
    }
    let schema = schema();
    let listed = schema["$defs"]["unspecified"]["items"]["enum"]
        .as_array()
        .unwrap();
    let listed: BTreeSet<&str> = listed.iter().map(|value| value.as_str().unwrap()).collect();
    assert_eq!(seen, listed);
}

// The semantic hash.

/// These values were computed from the JSON output by a separate Python program
/// that follows the steps of spec/plan.md. A change needs a new `ir_version`.
/// IR v4 before specifying Float64 comparisons (in test order):
/// sha256:ce6b0bd89b0c87e25385372374393346af49821d4ee45ea7f3936897309f22a1
/// sha256:fbbccffc404d6192165d30cf572d136ac2902c9d70fd0b380c5db8a7c93d8b3c
#[test]
fn the_hash_follows_its_definition() {
    let directory = project_without_data("plan-golden");
    let (_, report) = plan(&directory, &["main.geox"]);
    assert_eq!(
        report["plan"]["semantic_hash"],
        "sha256:959c30beb4e5793bb18b35377adedf68318b75843f663506809484b8647ffe86"
    );

    let manifest = manifest("plan-golden-scalars", &manifest_text(SCHEMA));
    let source = "from d |> filter s == \"a\\n\\t\\\"\\\\\u{7dc0}\" and f < -1.5e300 or f > 1 \
                  |> derive x = i - 9223372036854775807";
    assert_eq!(
        ir(&manifest, source).semantic_hash(),
        "sha256:ed4ebcb0b03da6aca8632778ccad542a6826d46a595c2050ed4ea7513d92003c"
    );
}

#[test]
fn the_hash_ignores_what_does_not_change_the_meaning() {
    let manifest = manifest("plan-hash-same", &manifest_text(SCHEMA));
    for (one, other) in [
        (
            "from d |> sort i",
            "# c\r\n\r\n from\td # c\n |>sort\n i# end",
        ),
        ("from d |> filter b", "from d |> filter ((b))"),
        ("from d |> sort i", "from d |> sort i asc"),
        (
            "from d |> filter b and bn and b",
            "from d |> filter (b and bn) and b",
        ),
        (
            "from d |> filter b and bn and b",
            "from d |> filter b and (bn and (b))",
        ),
        (
            "from d |> filter b or bn or b",
            "from d |> filter b or (bn or b)",
        ),
        (
            "from d |> filter b or bn and b",
            "from d |> filter b or (bn and b)",
        ),
        (
            "from d |> filter not i == 1",
            "from d |> filter not (i == 1)",
        ),
        (
            "from d |> derive x = f - f - f",
            "from d |> derive x = (f - f) - f",
        ),
        (
            "from d |> derive x = f * f + f",
            "from d |> derive x = (f * f) + f",
        ),
        ("from d |> derive x = 1 + 2 * 3", "from d |> derive x = 7"),
        ("from d |> filter f < 1", "from d |> filter f < 1.0"),
        ("from d |> filter f < 0.1", "from d |> filter f < 1.0e-1"),
        (
            "from d |> derive p = point(f, i)",
            "from d |> derive p = point(lat: i, lon: (f))",
        ),
    ] {
        let (one, other) = (ir(&manifest, one), ir(&manifest, other));
        assert_eq!(
            one.semantic_hash(),
            other.semantic_hash(),
            "{one:?} {other:?}"
        );
    }
}

#[test]
fn the_hash_sees_every_change_of_meaning() {
    let manifest = manifest("plan-hash-differs", &manifest_text(SCHEMA));
    let sources = [
        "from d",
        "from d |> filter b",
        "from d |> filter bn",
        "from d |> filter not b",
        "from d |> filter b and bn or b",
        "from d |> filter b and (bn or b)",
        "from d |> filter b and bn and b",
        "from d |> filter b or bn or b",
        "from d |> filter i == 1",
        "from d |> filter i != 1",
        "from d |> filter i < 1",
        "from d |> filter i <= 1",
        "from d |> filter i > 1",
        "from d |> filter i >= 1",
        "from d |> filter 1 < i",
        "from d |> filter i < 2",
        "from d |> filter not (i < 2) or b",
        "from d |> filter not (i < 2 or b)",
        "from d |> filter f < 1",
        "from d |> filter f < 1.0000000000000002",
        "from d |> filter s == \"1\"",
        "from d |> filter s == \"1 \"",
        "from d |> derive x = 1",
        "from d |> derive x = 1.0",
        "from d |> derive x = \"1\"",
        "from d |> derive x = true",
        "from d |> derive x = \"true\"",
        "from d |> derive y = 1",
        "from d |> derive x = f - f - f",
        "from d |> derive x = f - (f - f)",
        "from d |> derive x = f + f * f",
        "from d |> derive x = (f + f) * f",
        "from d |> derive x = f / f * f",
        "from d |> derive x = -f",
        "from d |> derive x = -(-f)",
        "from d |> derive p = point(f, i)",
        "from d |> derive p = point(i, f)",
        "from d |> derive p = point(f, i) |> derive c = h3(p, 2)",
        "from d |> derive p = point(f, i) |> derive c = h3(p, 3)",
        "from d |> select i, f",
        "from d |> select f, i",
        "from d |> select f",
        "from d |> select i |> derive f = 1.0 |> select f",
        "from d |> summarize n = count() by i",
        "from d |> summarize m = count() by i",
        "from d |> summarize n = count(), m = count() by i",
        "from d |> summarize n = count() by i, b",
        "from d |> summarize n = count() by b, i",
        "from d |> sort i",
        "from d |> sort i desc",
        "from d |> sort i, b",
        "from d |> sort b, i",
        "from d |> sort i |> filter b",
        "from d |> filter b |> sort i",
    ];
    let hashes: BTreeSet<String> = sources
        .iter()
        .map(|source| ir(&manifest, source).semantic_hash())
        .collect();
    assert_eq!(hashes.len(), sources.len());
}

#[test]
fn the_hash_covers_the_bound_schema_and_nothing_else_of_the_manifest() {
    let base = manifest_text("i = \"Int64\"\nu = \"Int64\"\n");
    let hash = |name: &str, text: &str, source: &str| {
        ir(&manifest(&format!("plan-manifest-{name}"), text), source).semantic_hash()
    };
    let source = "from d |> select i";
    let expected = hash("base", &base, source);
    let change = |from: &str, to: &str| {
        assert!(base.contains(from), "{from}");
        base.replacen(from, to, 1)
    };

    for (name, text) in [
        ("path", change("absent.csv", "other/file.csv")),
        ("project", change("\"test\"", "\"other\"")),
        ("policy", change("timeout_ms = 1", "timeout_ms = 2")),
        (
            "unused-dataset",
            change(
                "[policy]",
                "[datasets.e]\npath = \"e\"\nformat = \"csv\"\nschema = { x = 'Int64' }\n[policy]",
            ),
        ),
    ] {
        assert_eq!(hash(name, &text, source), expected, "{name}");
    }
    let mut hashes = BTreeSet::from([expected]);
    for (name, text) in [
        ("format", change("\"csv\"", "\"parquet\"")),
        ("type", change("i = \"Int64\"", "i = \"Float64\"")),
        ("nullable", change("i = \"Int64\"", "i = \"Int64?\"")),
        // The program does not use this field, but the scan declares it.
        ("unused-type", change("u = \"Int64\"", "u = \"Bool\"")),
        ("unused-name", change("u = \"Int64\"", "v = \"Int64\"")),
        (
            "added",
            change("u = \"Int64\"\n", "u = \"Int64\"\nv = \"Int64\"\n"),
        ),
        ("order", manifest_text("u = \"Int64\"\ni = \"Int64\"\n")),
    ] {
        assert!(hashes.insert(hash(name, &text, source)), "{name}");
    }
    let renamed = change("datasets.d]", "datasets.e]").replace("datasets.d.", "datasets.e.");
    assert!(hashes.insert(hash("dataset", &renamed, "from e |> select i")));
}

/// The gate of milestone M1. Only spans may differ after formatting.
#[test]
fn formatting_preserves_the_plan() {
    let directory = project_without_data("plan-format");
    let (_, before) = plan(&directory, &["main.geox"]);
    let messy = format!(
        "# c\n{}",
        FIXTURE.replace("|>", "\r\n\t|>").replace(',', " ,")
    );
    fs::write(directory.join("--json"), &messy).unwrap();
    // After `--` the name of the file may look like an option.
    let (status, after) = plan(&directory, &["--", "--json"]);
    assert_eq!(status, Some(0));
    assert_eq!(
        after["plan"]["semantic_hash"],
        before["plan"]["semantic_hash"]
    );

    fn without_spans(value: &Value) -> Value {
        match value {
            Value::Object(object) => {
                let kept = object.iter().filter(|(key, _)| *key != "span");
                kept.map(|(key, value)| (key.clone(), without_spans(value)))
                    .collect()
            }
            Value::Array(values) => values.iter().map(without_spans).collect(),
            scalar => scalar.clone(),
        }
    }
    assert_ne!(after["plan"]["ir"], before["plan"]["ir"]);
    assert_eq!(
        without_spans(&after["plan"]["ir"]),
        without_spans(&before["plan"]["ir"])
    );
}

// The command.

#[test]
fn plan_fails_like_check() {
    let directory = project_without_data("plan-invalid");
    for (file, code) in [
        ("invalid-resolution.geox", "GX-TYPE-001"),
        ("unknown-field.geox", "GX-BIND-001"),
        ("nullable-input.geox", "GX-TYPE-002"),
        ("invalid-syntax.geox", "GX-PARSE-001"),
        ("missing.geox", "GX-CLI-003"),
    ] {
        let (status, report) = plan(&directory, &[file]);
        assert_eq!(status, Some(2), "{file}");
        assert_eq!(report["diagnostics"][0]["code"], code);
        assert_eq!(report.get("plan"), None);
    }
    fs::remove_file(directory.join("geox.toml")).unwrap();
    let (status, report) = plan(&directory, &["main.geox"]);
    assert_eq!(status, Some(2));
    assert_eq!(report["diagnostics"][0]["code"], "GX-MANIFEST-001");
}

/// Opening a pipe that nobody writes to would block forever.
#[cfg(unix)]
#[test]
fn plan_never_opens_the_data() {
    let directory = project_without_data("plan-pipe");
    let made = Command::new("mkfifo")
        .arg(directory.join("pings.csv"))
        .status();
    assert!(made.unwrap().success());
    assert_eq!(plan(&directory, &["main.geox"]).0, Some(0));
}

#[test]
fn plan_text() {
    let directory = project_without_data("plan-text");
    fs::write(directory.join("ties.geox"), "from pings |> sort lon").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_geox"))
        .args(["plan", "ties.geox"])
        .current_dir(&directory)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(0));
    let text = String::from_utf8(output.stdout).unwrap();
    for part in [
        "semantic hash: sha256:",
        "n1 scan pings, bytes 5..10\n  output: lon: Float64?, lat: Float64?\n",
        "n2 sort, bytes 14..22\n",
        "  unspecified: nan_comparison, null_placement, sort_ties\n",
        "effects: dataset_read, compute\n",
        "requested policy, not granted:\n  read roots: .\n  write roots: out\n",
        "unknown: dataset_availability, ",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

// Hostile input.

#[test]
fn the_deepest_plan_does_not_overflow_the_stack() {
    // Half of the usual main thread. An unoptimized build needs about 2 MiB, and
    // the type checker alone needs about 1.5 MiB of that.
    let builder = std::thread::Builder::new().stack_size(4 << 20);
    let work = || {
        let manifest = manifest("plan-deep", &manifest_text(SCHEMA));
        // Every precedence level adds a node at every nesting level.
        let numeric = "f + f * -(";
        let logical = "b or b and not b == is_present(";
        for open in ["(", numeric, logical, "is_present(", "b and (b or ("] {
            let depth = MAX_NESTING / open.matches('(').count();
            let inner = if open == numeric || open == "is_present(" {
                "f"
            } else {
                "b"
            };
            let nested = open.repeat(depth) + inner + &")".repeat(MAX_NESTING);
            let ir = ir(&manifest, &format!("from d |> derive x = {nested}"));
            assert_eq!(ir.semantic_hash(), ir.clone().semantic_hash());
            let json = serde_json::to_string(&ir).unwrap();
            let mut level = 0_i32;
            let levels = json.bytes().map(|byte| {
                level += i32::from(matches!(byte, b'{' | b'['));
                level -= i32::from(matches!(byte, b'}' | b']'));
                level
            });
            let deepest = levels.max().unwrap();
            assert!(deepest <= 1_300, "{open} nests {deepest} deep");
        }
        for operator in ["+", "and", "=="] {
            let operand = if operator == "+" { "f" } else { "b" };
            let chain = match operator {
                "==" => format!("b{}", " and b == b".repeat(50_000)),
                _ => format!(
                    "{operand}{}",
                    format!(" {operator} {operand}").repeat(50_000)
                ),
            };
            let ir = ir(&manifest, &format!("from d |> derive x = {chain}"));
            assert_eq!(ir.semantic_hash().len(), 71);
        }
    };
    builder.spawn(work).unwrap().join().unwrap();
}

#[test]
fn a_plan_too_large_to_list_is_an_error() {
    let fields: String = (0..1_000).map(|i| format!("f{i} = \"Bool\"\n")).collect();
    let text = manifest_text(&fields);
    let project = manifest("plan-large", &text);
    let source = format!("from d{}", " |> sort f0".repeat(10_000));
    let errors = try_lower(&project, &source).unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].code.as_str(), "GX-PLAN-001");
    let span = errors[0].span.as_ref().unwrap().span;
    assert_eq!(&source[span.start()..span.end()], "sort f0");
    // A narrow schema leaves room for many stages.
    let narrow = manifest("plan-narrow", &manifest_text("f0 = \"Bool\"\n"));
    assert_eq!(ir(&narrow, &source).nodes.len(), 10_001);

    // Long names count as well.
    let name = "x".repeat(500_000);
    let long = manifest(
        "plan-long-name",
        &manifest_text(&format!("{name} = \"Bool\"\n")),
    );
    let source = format!("from d{}", " |> filter true".repeat(100));
    assert!(try_lower(&long, &source).is_err());

    let directory = fresh_directory("plan-large-command");
    fs::write(directory.join("geox.toml"), &text).unwrap();
    let source = format!("from d{}", " |> sort f0".repeat(10_000));
    fs::write(directory.join("large.geox"), source).unwrap();
    let (status, report) = plan(&directory, &["large.geox"]);
    assert_eq!(status, Some(6));
    assert_eq!(report["diagnostics"][0]["phase"], "plan");
}

#[test]
fn projection_tracks_the_latitude_check_separately_from_point_construction() {
    let manifest = manifest("plan-projection", &manifest_text(SCHEMA));
    let program = ir(
        &manifest,
        "from d |> derive p = point(i, f) \
        |> derive a = web_mercator(p) |> derive projected = web_mercator(point(i, 85)) \
        |> derive c = web_mercator(point(0, f))",
    );
    assert_valid(&program);
    let ir = serde_json::to_value(program).unwrap();
    assert_eq!(ir["ir_version"], 5);
    let nodes = &ir["nodes"];
    let latitude = json!({"min": -85.0511287798066, "max": 85.0511287798066});
    for index in [2, 4] {
        let call = &nodes[index]["value"];
        assert_eq!(call["function"], "web_mercator");
        assert_eq!(call["type"], "Point<EPSG:3857>");
        assert_eq!(call["args"][0]["runtime_latitude_range"], latitude);
        assert_eq!(call["args"][0]["runtime_range"], Value::Null);
    }
    let constant = &nodes[3]["value"]["args"][0];
    assert!(constant.get("runtime_latitude_range").is_none());
    assert_eq!(
        constant["value"]["args"][0]["runtime_range"],
        json!({"min": -180, "max": 180})
    );
}
