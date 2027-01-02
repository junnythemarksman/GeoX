//! The installed CLI's vocabulary. No worker probes or policy decisions.

use geox::diagnostics::{Code, SCHEMA_VERSION};
use geox::ir::IR_VERSION;
use geox::manifest::LANGUAGE_VERSION;
use geox::registry::BUILTINS;
use serde_json::{json, Value};

use super::stage::STAGES;
use crate::cli::Success;

// Separate modes when their effects differ. Command effects describe actual
// access, unlike logical plan effects which describe a future execution.
const COMMANDS: &[(&str, &[&str])] = &[
    ("--version", &[]),
    ("--help", &[]),
    ("agent skill", &[]),
    ("agent capabilities", &[]),
    ("agent review <file>", &["source_read", "manifest_read"]),
    ("docs search <query>", &[]),
    ("docs show <name>", &[]),
    ("docs stage <name>", &[]),
    ("docs diagnostic <code>", &[]),
    ("fmt --check <file>", &["source_read"]),
    ("fmt <file>", &["source_read", "source_write"]),
    ("schema <dataset>", &["manifest_read"]),
    ("check <file>", &["source_read", "manifest_read"]),
    ("plan <file>", &["source_read", "manifest_read"]),
    (
        "preview <file> --limit <rows>",
        &[
            "source_read",
            "manifest_read",
            "worker",
            "dataset_read",
            "rows_stdout",
        ],
    ),
    (
        "run <file> --output <path>",
        &[
            "source_read",
            "manifest_read",
            "worker",
            "dataset_read",
            "output_write",
        ],
    ),
];

pub fn capabilities() -> Success {
    let compiler = env!("CARGO_PKG_VERSION");
    let stages: Vec<_> = STAGES.iter().map(|s| s.name).collect();
    let codes = Code::ALL.map(Code::as_str);
    let mut text = format!(
        "GeoX {compiler}  language {LANGUAGE_VERSION}  IR {IR_VERSION}  diagnostics {SCHEMA_VERSION}\n\
         This index grants no access and does not check worker availability.\n\n\
         Commands and possible effects (all accept --json)"
    );
    let commands: Vec<Value> = COMMANDS
        .iter()
        .map(|(usage, effects)| {
            text.push_str(&format!("\n  {usage}"));
            if !effects.is_empty() {
                text.push_str(&format!("  [{}]", effects.join(", ")));
            }
            json!({"usage": usage, "effects": effects})
        })
        .collect();
    text.push_str(&format!(
        "\n\nStages (docs stage)\n  {}\n\nBuiltins (docs show)",
        stages.join(", ")
    ));
    let builtins: Vec<Value> = BUILTINS
        .iter()
        .map(|b| {
            let signature = b.signature();
            text.push_str(&format!("\n  {signature}"));
            json!({
                "name": b.name,
                "operator_id": b.operator_id,
                "signature": signature,
                "aggregate": b.aggregate,
                "effects": b.effects,
            })
        })
        .collect();
    text.push_str(&format!(
        "\n\nDiagnostic codes (docs diagnostic)\n  {}",
        codes.join(", ")
    ));
    Success {
        text,
        fields: vec![(
            "capabilities",
            json!({
                "schema_version": 1,
                "compiler": compiler,
                "language": LANGUAGE_VERSION,
                "ir": IR_VERSION,
                "diagnostics": SCHEMA_VERSION,
                "commands": commands,
                "stages": stages,
                "builtins": builtins,
                "diagnostic_codes": codes.as_slice(),
            }),
        )],
    }
}
