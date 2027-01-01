//! The builtin registry and `geox docs`.

use std::collections::BTreeSet;

use geox::registry::{lookup, search, BUILTINS};
use geox::syntax::format::format;
use geox::syntax::parser::parse;
use serde_json::{json, Value};

use crate::cli::{assert_failure, geox, geox_json};

fn names(query: &str) -> Vec<&'static str> {
    search(query).iter().map(|builtin| builtin.name).collect()
}

fn keys(object: &Value) -> BTreeSet<&str> {
    let object = object.as_object().unwrap();
    object.keys().map(String::as_str).collect()
}

fn strings(values: &Value) -> BTreeSet<&str> {
    let values = values.as_array().unwrap();
    values.iter().map(|v| v.as_str().unwrap()).collect()
}

#[test]
fn every_example_parses_and_is_canonical() {
    for builtin in BUILTINS {
        assert!(!builtin.examples.is_empty(), "{}", builtin.name);
        for example in builtin.examples {
            parse(example, "example.geox").unwrap();
            assert_eq!(format(example, "example.geox").unwrap(), *example);
            assert!(example.contains(&format!("{}(", builtin.name)));
        }
    }
}

#[test]
fn names_and_operator_ids() {
    let ids: Vec<_> = BUILTINS.iter().map(|b| (b.name, b.operator_id)).collect();
    assert_eq!(
        ids,
        [
            ("is_present", "is_present"),
            ("utc_window", "utc_window"),
            ("point", "point"),
            ("h3", "h3"),
            ("count", "count_rows"),
            ("web_mercator", "web_mercator"),
            ("inverse_web_mercator", "inverse_web_mercator"),
            ("h3_parent", "h3_parent"),
            ("h3_boundary", "h3_boundary"),
            ("h3_area", "h3_area"),
            ("planar_area", "planar_area"),
            ("spherical_area", "spherical_area"),
            ("planar_distance", "planar_distance"),
            ("great_circle_distance", "great_circle_distance"),
        ]
    );
}

#[test]
fn signatures() {
    let signatures: Vec<_> = BUILTINS.iter().map(|b| b.signature()).collect();
    assert_eq!(
        signatures,
        [
            "is_present(value: T?) -> Bool",
            "utc_window(timestamp: Timestamp<UTC,ms>, hours: Int64) -> Timestamp<UTC,ms>",
            "point(lon: Float64 or Int64, lat: Float64 or Int64) -> Point<OGC:CRS84>",
            "h3(position: Point<OGC:CRS84>, resolution: Int64) -> H3Cell<resolution>",
            "count() -> Int64",
            "web_mercator(position: Point<OGC:CRS84>) -> Point<EPSG:3857>",
            "inverse_web_mercator(position: Point<EPSG:3857>) -> Point<OGC:CRS84>",
            "h3_parent(cell: H3Cell<R>, resolution: Int64) -> H3Cell<resolution>",
            "h3_boundary(cell: H3Cell<R>) -> H3Boundary<OGC:CRS84>",
            "h3_area(cell: H3Cell<R>) -> Area<m²>",
            "planar_area(geometry: Polygon<EPSG:3857> or MultiPolygon<EPSG:3857>) -> ProjectedArea<m²>",
            "spherical_area(geometry: Polygon<OGC:CRS84> or MultiPolygon<OGC:CRS84>) -> SphericalArea<m²>",
            "planar_distance(start: Point<EPSG:3857>, end: Point<EPSG:3857>) -> ProjectedDistance<m>",
            "great_circle_distance(start: Point<OGC:CRS84>, end: Point<OGC:CRS84>) -> SphericalDistance<m>",
        ]
    );
}

#[test]
fn search_matches_every_word_and_ranks_names_first() {
    assert_eq!(
        names("point"),
        [
            "point",
            "h3",
            "web_mercator",
            "inverse_web_mercator",
            "planar_distance",
            "great_circle_distance"
        ]
    );
    assert_eq!(names("count"), ["count"]);
    assert_eq!(names("  RESOLUTION\tH3 "), ["h3", "h3_parent"]);
    assert_eq!(names("gx-type-002"), ["point"]);
    assert_eq!(names("count_rows"), ["count"]);
    assert_eq!(names("latitude resolution"), [""; 0]);
}

#[test]
fn search_json() {
    let (status, report) = geox_json(&["docs", "search", "Resolution", "--json"]);
    assert_eq!(status, Some(0));
    let h3 = lookup("h3").unwrap();
    let parent = lookup("h3_parent").unwrap();
    assert_eq!(
        report,
        json!({
            "schema_version": 1,
            "ok": true,
            "diagnostics": [],
            "docs": {
                "schema_version": 1,
                "query": "Resolution",
                "results": [{
                    "name": "h3",
                    "operator_id": "h3",
                    "signature": h3.signature(),
                    "summary": h3.summary,
                }, {
                    "name": "h3_parent",
                    "operator_id": "h3_parent",
                    "signature": parent.signature(),
                    "summary": parent.summary,
                }]
            }
        })
    );
}

#[test]
fn search_without_a_match_succeeds() {
    let (status, report) = geox_json(&["docs", "search", "buffer", "--json"]);
    assert_eq!(status, Some(0));
    assert_eq!(report["docs"]["results"], json!([]));

    let output = geox(&["docs", "search", "buffer"]);
    assert_eq!(output.status.code(), Some(0));
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.starts_with("No builtin matches `buffer`."));
}

#[test]
fn show_describes_every_builtin() {
    for builtin in BUILTINS {
        let (status, report) = geox_json(&["docs", "show", builtin.name, "--json"]);
        assert_eq!(status, Some(0));
        let shown = &report["docs"]["builtin"];
        assert_eq!(shown["name"], builtin.name);
        assert_eq!(shown["examples"], json!(builtin.examples));

        let output = geox(&["docs", "show", builtin.name]);
        assert_eq!(output.status.code(), Some(0));
        let text = String::from_utf8(output.stdout).unwrap();
        assert!(text.starts_with(&builtin.signature()));
        let status = report["docs"]["status"].as_str().unwrap();
        assert!(status.contains("`geox run` requires a matching local `geox-worker`"));
        assert!(text.trim_end().ends_with(status));
        for code in builtin.diagnostics {
            assert!(text.contains(code.code.as_str()));
        }
    }
}

#[test]
fn show_json_diagnostics() {
    let (_, report) = geox_json(&["--json", "docs", "show", "point"]);
    assert_eq!(
        report["docs"]["builtin"]["diagnostics"],
        json!([
            {
                "code": "GX-TYPE-001",
                "phase": "typecheck",
                "condition": "A constant coordinate is outside its allowed range."
            },
            {
                "code": "GX-TYPE-002",
                "phase": "typecheck",
                "condition": "An argument is nullable."
            },
            {
                "code": "GX-DATA-001",
                "phase": "input",
                "condition": "A coordinate in the input data is outside its allowed range."
            }
        ])
    );
}

#[test]
fn unknown_name_exits_3() {
    // Names are case-sensitive, as in programs.
    for args in [
        &["docs", "show", "H3", "--json"][..],
        &["docs", "show", "--json", "--", "H3"],
    ] {
        let report = assert_failure(args, 3, "GX-DOCS-001");
        let diagnostic = &report["diagnostics"][0];
        assert_eq!(diagnostic["actual"], json!({"name": "H3"}));
        assert_eq!(
            diagnostic["expected"],
            json!({"names": ["is_present", "utc_window", "point", "h3", "count", "web_mercator",
                             "inverse_web_mercator", "h3_parent", "h3_boundary", "h3_area",
                             "planar_area", "spherical_area", "planar_distance", "great_circle_distance"]})
        );
        assert_eq!(report.get("docs"), None);
    }
}

#[test]
fn usage_errors_exit_2() {
    for args in [
        &["docs", "--json"][..],
        &["docs", "list", "h3", "--json"],
        &["docs", "search", "--json"],
        &["docs", "search", " ", "--json"],
        &["docs", "search", "h3", "cell", "--json"],
        &["docs", "show", "--json"],
        &["docs", "show", "--all", "--json"],
        &["docs", "show", "h3", "point", "--json"],
    ] {
        assert_failure(args, 2, "GX-CLI-001");
    }
}

/// Every emitted object has exactly the properties its schema declares, and
/// the schema requires all of them.
#[test]
fn schema_declares_the_emitted_fields() {
    let schema: Value =
        serde_json::from_str(include_str!("../../spec/schemas/docs-v1.json")).unwrap();
    let defs = &schema["$defs"];
    let (_, search) = geox_json(&["docs", "search", "h3", "--json"]);
    let (_, show) = geox_json(&["docs", "show", "h3", "--json"]);
    let builtin = &show["docs"]["builtin"];
    for (value, definition) in [
        (&search["docs"], &defs["search"]),
        (&search["docs"]["results"][0], &defs["result"]),
        (&show["docs"], &defs["show"]),
        (builtin, &defs["builtin"]),
        (&builtin["params"][0], &defs["param"]),
        (&builtin["diagnostics"][0], &defs["builtin_diagnostic"]),
    ] {
        assert_eq!(keys(value), keys(&definition["properties"]));
        assert_eq!(keys(value), strings(&definition["required"]));
    }
}
