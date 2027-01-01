//! JSON shape, code catalog, exit codes and agreement with the published schema.

use std::collections::BTreeSet;

use geox::diagnostics::{
    Code, Diagnostic, Edit, ExitCode, Fix, Location, Phase, Report, Severity, Span,
};
use serde_json::{json, Value};

fn location(start: usize, end: usize) -> Location {
    Location {
        file: "examples/h3.geox".into(),
        span: Span::new(start, end),
    }
}

/// The example of roadmap section 6.2.
fn resolution_diagnostic() -> Diagnostic {
    Diagnostic {
        span: Some(location(95, 97)),
        expected: Some(json!({"type": "integer", "min": 0, "max": 15})),
        actual: Some(json!({"value": 16})),
        hint: Some(
            "Choose a resolution from 0 to 15 according to the required spatial granularity."
                .into(),
        ),
        ..Diagnostic::error(
            Code::TypeOutOfRange,
            "H3 resolution is outside the supported range.",
        )
    }
}

fn fix() -> Fix {
    Fix {
        description: "Insert the missing parenthesis.".into(),
        source_digest: format!("sha256:{}", "0".repeat(64)),
        semantics_preserving: false,
        edits: vec![Edit {
            span: location(97, 97),
            replacement: ")".into(),
        }],
    }
}

fn schema() -> Value {
    serde_json::from_str(include_str!("../../spec/schemas/diagnostics-v1.json")).unwrap()
}

fn strings(values: &Value) -> BTreeSet<&str> {
    let values = values.as_array().unwrap();
    values.iter().map(|v| v.as_str().unwrap()).collect()
}

fn keys(object: &Value) -> BTreeSet<&str> {
    let object = object.as_object().unwrap();
    object.keys().map(String::as_str).collect()
}

#[test]
fn report_matches_the_roadmap_example() {
    let report = Report::new(vec![resolution_diagnostic()]);
    assert_eq!(
        serde_json::to_value(&report).unwrap(),
        json!({
            "schema_version": 1,
            "ok": false,
            "diagnostics": [{
                "code": "GX-TYPE-001",
                "severity": "error",
                "phase": "typecheck",
                "message": "H3 resolution is outside the supported range.",
                "span": {"file": "examples/h3.geox", "start": 95, "end": 97},
                "expected": {"type": "integer", "min": 0, "max": 15},
                "actual": {"value": 16},
                "hint": "Choose a resolution from 0 to 15 according to the required spatial granularity.",
                "fixes": []
            }]
        })
    );
}

#[test]
fn absent_details_are_null() {
    let value = serde_json::to_value(Diagnostic::error(Code::CliUsage, "Bad usage.")).unwrap();
    for key in ["span", "expected", "actual", "hint"] {
        assert_eq!(value.get(key), Some(&Value::Null), "{key}");
    }
}

#[test]
fn fix_shape() {
    assert_eq!(
        serde_json::to_value(fix()).unwrap(),
        json!({
            "description": "Insert the missing parenthesis.",
            "source_digest": format!("sha256:{}", "0".repeat(64)),
            "semantics_preserving": false,
            "edits": [{
                "span": {"file": "examples/h3.geox", "start": 97, "end": 97},
                "replacement": ")"
            }]
        })
    );
}

#[test]
fn text_rendering() {
    assert_eq!(
        resolution_diagnostic().to_string(),
        "error[GX-TYPE-001]: H3 resolution is outside the supported range.\n  \
         at examples/h3.geox, bytes 95..97\n  \
         hint: Choose a resolution from 0 to 15 according to the required spatial granularity."
    );
}

#[test]
fn catalog_ids_phases_and_exits() {
    let expected = [
        ("GX-CLI-001", Phase::Cli, 2),
        ("GX-CLI-002", Phase::Cli, 3),
        ("GX-CLI-003", Phase::Cli, 2),
        ("GX-CLI-004", Phase::Cli, 5),
        ("GX-FMT-001", Phase::Cli, 2),
        ("GX-DOCS-001", Phase::Cli, 3),
        ("GX-PARSE-001", Phase::Parse, 2),
        ("GX-BIND-001", Phase::Bind, 2),
        ("GX-BIND-002", Phase::Bind, 2),
        ("GX-BIND-003", Phase::Bind, 2),
        ("GX-BIND-004", Phase::Bind, 2),
        ("GX-BIND-005", Phase::Bind, 2),
        ("GX-BIND-006", Phase::Bind, 2),
        ("GX-BIND-007", Phase::Bind, 2),
        ("GX-BIND-008", Phase::Bind, 2),
        ("GX-TYPE-001", Phase::Typecheck, 2),
        ("GX-TYPE-002", Phase::Typecheck, 2),
        ("GX-TYPE-003", Phase::Typecheck, 2),
        ("GX-TYPE-004", Phase::Typecheck, 2),
        ("GX-TYPE-005", Phase::Typecheck, 2),
        ("GX-TYPE-006", Phase::Typecheck, 2),
        ("GX-TYPE-007", Phase::Typecheck, 2),
        ("GX-SCHEMA-001", Phase::Input, 5),
        ("GX-DATA-001", Phase::Input, 5),
        ("GX-DATA-002", Phase::Input, 5),
        ("GX-DATA-003", Phase::Input, 5),
        ("GX-MANIFEST-001", Phase::Manifest, 2),
        ("GX-MANIFEST-002", Phase::Manifest, 2),
        ("GX-MANIFEST-003", Phase::Manifest, 2),
        ("GX-MANIFEST-004", Phase::Manifest, 2),
        ("GX-MANIFEST-005", Phase::Manifest, 2),
        ("GX-MANIFEST-006", Phase::Manifest, 2),
        ("GX-MANIFEST-007", Phase::Manifest, 2),
        ("GX-MANIFEST-008", Phase::Manifest, 2),
        ("GX-MANIFEST-009", Phase::Manifest, 2),
        ("GX-PLAN-001", Phase::Plan, 6),
        ("GX-SCHEMA-002", Phase::Input, 5),
        ("GX-POLICY-001", Phase::Policy, 4),
        ("GX-POLICY-002", Phase::Policy, 6),
        ("GX-RUN-001", Phase::Run, 5),
        ("GX-RUN-002", Phase::Run, 3),
        ("GX-RUN-003", Phase::Run, 6),
        ("GX-RUN-004", Phase::Run, 6),
        ("GX-RUN-005", Phase::Run, 3),
        ("GX-RUN-006", Phase::Run, 5),
        ("GX-RUN-007", Phase::Run, 6),
    ];
    let actual: Vec<_> = Code::ALL
        .iter()
        .map(|code| (code.as_str(), code.phase(), code.exit_code() as u8))
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn exit_code_values() {
    let values = [
        ExitCode::Success,
        ExitCode::Internal,
        ExitCode::InvalidProgram,
        ExitCode::Unsupported,
        ExitCode::PolicyDenied,
        ExitCode::RunFailed,
        ExitCode::LimitOrCanceled,
        ExitCode::TestsFailed,
    ];
    assert_eq!(values.map(|code| code as u8), [0, 1, 2, 3, 4, 5, 6, 7]);
}

#[test]
fn report_outcome_follows_the_first_error() {
    let warning = Diagnostic {
        severity: Severity::Warning,
        ..Diagnostic::error(Code::DataCoordinateOutOfRange, "A warning.")
    };
    let error = Diagnostic::error(Code::BindUnknownField, "An error.");

    let empty = Report::new(vec![]);
    assert!(empty.ok());
    assert_eq!(empty.exit_code(), ExitCode::Success);

    let warned = Report::new(vec![warning.clone()]);
    assert!(warned.ok());
    assert_eq!(warned.exit_code(), ExitCode::Success);

    let failed = Report::new(vec![warning, error]);
    assert!(!failed.ok());
    assert_eq!(failed.exit_code(), ExitCode::InvalidProgram);
}

#[test]
fn schema_enumerates_the_catalog() {
    let schema = schema();
    let diagnostic = &schema["$defs"]["diagnostic"]["properties"];
    let codes = Code::ALL.iter().map(|code| code.as_str()).collect();
    assert_eq!(strings(&diagnostic["code"]["enum"]), codes);

    let phases: Vec<_> = Code::ALL
        .iter()
        .map(|code| serde_json::to_value(code.phase()).unwrap())
        .collect();
    assert_eq!(
        strings(&diagnostic["phase"]["enum"]),
        strings(&Value::from(phases))
    );
    assert_eq!(
        diagnostic["severity"]["enum"],
        json!([Severity::Error, Severity::Warning])
    );
}

/// Every emitted object has exactly the properties its schema declares, and
/// the schema requires all of them.
#[test]
fn schema_declares_the_emitted_fields() {
    let mut diagnostic = resolution_diagnostic();
    diagnostic.fixes = vec![fix()];
    let report = serde_json::to_value(Report::new(vec![diagnostic])).unwrap();
    let schema = schema();
    let defs = &schema["$defs"];
    let emitted = &report["diagnostics"][0];
    let emitted_fix = &emitted["fixes"][0];

    for (value, definition) in [
        (&report, &schema),
        (emitted, &defs["diagnostic"]),
        (&emitted["span"], &defs["span"]),
        (emitted_fix, &defs["fix"]),
        (&emitted_fix["edits"][0], &defs["edit"]),
    ] {
        assert_eq!(keys(value), keys(&definition["properties"]));
        assert_eq!(keys(value), strings(&definition["required"]));
    }
    assert_eq!(
        schema["properties"]["schema_version"]["const"],
        report["schema_version"]
    );
}
