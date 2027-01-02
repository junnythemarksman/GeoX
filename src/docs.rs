//! Offline discovery for this build. These commands never inspect the project.
//!
//! `spec/schemas/docs-v1.json` describes the `docs` field of the JSON report.
//! New fields may be added without a new [`DOCS_VERSION`].

mod capabilities;
mod diagnostic;
mod stage;

pub use capabilities::capabilities;
pub use diagnostic::diagnostic_command;
pub use stage::stage_command;

use geox::diagnostics::{Code, Diagnostic, Report};
use geox::registry::{lookup, search, Builtin, BUILTINS};
use serde_json::{json, Value};

use crate::cli::Success;

/// Version of the `docs` field.
const DOCS_VERSION: u32 = 1;

const STATUS: &str = "`geox check` and `geox plan` work without a worker. \
                      `geox run` requires a matching local `geox-worker`.";

fn unknown_topic(kind: &str, name: &str) -> Report {
    Report::new(vec![Diagnostic {
        actual: Some(json!({"kind": kind, "name": name})),
        hint: Some("Use `geox agent capabilities` to check the exact spelling.".into()),
        ..Diagnostic::error(
            Code::DocsUnknownName,
            format!("No {kind} entry for `{name}`."),
        )
    }])
}

/// Lists the builtins that match `query`. Finding none is not an error.
pub fn search_command(query: &str) -> Success {
    let found = search(query);
    let text = if found.is_empty() {
        let names = names().join(", ");
        format!("No builtin matches `{query}`. The builtins are {names}.")
    } else {
        let entries: Vec<String> = found
            .iter()
            .map(|builtin| format!("{}\n    {}", builtin.signature(), builtin.summary))
            .collect();
        entries.join("\n")
    };
    let results: Vec<Value> = found
        .iter()
        .map(|builtin| {
            json!({
                "name": builtin.name,
                "operator_id": builtin.operator_id,
                "signature": builtin.signature(),
                "summary": builtin.summary,
            })
        })
        .collect();
    Success {
        text,
        fields: vec![(
            "docs",
            json!({"schema_version": DOCS_VERSION, "query": query, "results": results}),
        )],
    }
}

/// Shows the builtin with exactly this name.
pub fn show_command(name: &str) -> Result<Success, Report> {
    let builtin = lookup(name).ok_or_else(|| {
        Report::new(vec![Diagnostic {
            expected: Some(json!({"names": names()})),
            actual: Some(json!({"name": name})),
            hint: Some(format!("The builtins are {}.", names().join(", "))),
            ..Diagnostic::error(
                Code::DocsUnknownName,
                format!("GeoX has no builtin named `{name}`."),
            )
        }])
    })?;
    Ok(Success {
        text: show_text(builtin),
        fields: vec![(
            "docs",
            json!({
                "schema_version": DOCS_VERSION,
                "status": STATUS,
                "builtin": show_json(builtin),
            }),
        )],
    })
}

fn names() -> Vec<&'static str> {
    BUILTINS.iter().map(|builtin| builtin.name).collect()
}

fn show_json(builtin: &Builtin) -> Value {
    let params: Vec<Value> = builtin
        .params
        .iter()
        .map(|param| {
            json!({
                "name": param.name,
                "type": param.type_name,
                "description": param.description,
            })
        })
        .collect();
    let diagnostics: Vec<Value> = builtin
        .diagnostics
        .iter()
        .map(|diagnostic| {
            json!({
                "code": diagnostic.code.as_str(),
                "phase": diagnostic.code.phase(),
                "condition": diagnostic.condition,
            })
        })
        .collect();
    json!({
        "name": builtin.name,
        "operator_id": builtin.operator_id,
        "signature": builtin.signature(),
        "summary": builtin.summary,
        "aggregate": builtin.aggregate,
        "params": params,
        "result_type": builtin.result_type,
        "null_behavior": builtin.null_behavior,
        "semantics": builtin.semantics,
        "diagnostics": diagnostics,
        "effects": builtin.effects,
        "examples": builtin.examples,
    })
}

fn show_text(builtin: &Builtin) -> String {
    let params = builtin.params.iter().map(|param| {
        format!(
            "{}: {}\n    {}",
            param.name, param.type_name, param.description
        )
    });
    let diagnostics = builtin
        .diagnostics
        .iter()
        .map(|diagnostic| format!("{}  {}", diagnostic.code.as_str(), diagnostic.condition));
    let owned = |lines: &[&str]| lines.iter().map(|line| (*line).to_owned()).collect();
    let sections: [(&str, Vec<String>); 8] = [
        ("Operator ID", vec![builtin.operator_id.to_owned()]),
        ("Parameters", params.collect()),
        ("Result", vec![builtin.result_type.to_owned()]),
        ("Nulls", vec![builtin.null_behavior.to_owned()]),
        ("Semantics", owned(builtin.semantics)),
        (
            "Diagnostics specific to this builtin",
            diagnostics.collect(),
        ),
        ("Effects", owned(builtin.effects)),
        ("Examples", owned(builtin.examples)),
    ];
    let mut text = format!("{}\n{}\n", builtin.signature(), builtin.summary);
    for (title, entries) in sections {
        text.push_str(&format!("\n{title}:\n"));
        if entries.is_empty() {
            text.push_str("  none\n");
        }
        for line in entries.iter().flat_map(|entry| entry.lines()) {
            text.push_str(&format!("  {line}\n"));
        }
    }
    text.push_str(&format!("\n{STATUS}"));
    text
}
