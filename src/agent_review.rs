//! Static, data-free execution-readiness summary for agent workflows.

use std::collections::BTreeSet;

use geox::diagnostics::Diagnostic;
use geox::ir::{lower, Effect, Unspecified};
use serde_json::{json, Value};

use crate::{check, cli::Success};

fn guidance(reason: Unspecified) -> &'static str {
    match reason {
        Unspecified::NullOperand => "Review nullable operands and the intended null semantics.",
        Unspecified::IntegerOverflow => "Review the integer range and intended overflow semantics.",
        Unspecified::FloatNonFinite => {
            "Review arithmetic and the intended non-finite-value semantics."
        }
        Unspecified::NanComparison => "Review grouping or ordering when NaN values may occur.",
        Unspecified::NullGroupKey => "Review how nullable group keys should be handled.",
        Unspecified::NullPlacement => "Review the intended position of null sort keys.",
        Unspecified::SortTies => "Review the intended ordering of distinguishable tied rows.",
        Unspecified::OrderAfterSort => "Review the placement of sorting and subsequent operations.",
    }
}

/// Check and lower without opening data; do not claim that execution is safe.
pub fn run(file: &str) -> Result<Success, Vec<Diagnostic>> {
    let (program, manifest) = check::load(file)?;
    let ir = lower(&program, &manifest, file)?;
    let blockers: Vec<Value> = ir
        .nodes
        .iter()
        .flat_map(|node| {
            node.unspecified.iter().map(move |reason| {
                json!({"node": node.id, "operation": node.operation.name(),
                    "span": node.span, "reason": reason.name(), "guidance": guidance(*reason)})
            })
        })
        .collect();
    let effects: BTreeSet<Effect> = ir
        .nodes
        .iter()
        .flat_map(|node| &node.effects)
        .copied()
        .collect();
    let effects: Vec<&str> = effects.into_iter().map(Effect::name).collect();
    let output: Vec<Value> = ir
        .nodes
        .last()
        .into_iter()
        .flat_map(|node| &node.output)
        .map(|field| {
            json!({"name": field.field.name, "type": field.ty.to_string(),
                   "nullable": field.nullable, "geometry": field.geometry})
        })
        .collect();
    let status = if blockers.is_empty() {
        "unknown"
    } else {
        "blocked"
    };
    let mut text = format!(
        "Static review: {status}; {} known blocker(s). Data, authorization and runtime behavior remain unverified.",
        blockers.len()
    );
    for node in &ir.nodes {
        for reason in &node.unspecified {
            text.push_str(&format!(
                "\n  {} {} bytes {}..{}: {}. {}",
                node.id,
                node.operation.name(),
                node.span.start(),
                node.span.end(),
                reason.name(),
                guidance(*reason)
            ));
        }
    }
    Ok(Success {
        text,
        fields: vec![(
            "agent_review",
            json!({
                "schema_version": 1, "status": status, "semantic_hash": ir.semantic_hash(),
                "output": output, "effects": effects, "blockers": blockers,
                "unknowns": ["dataset_availability", "input_bytes", "input_rows", "output_rows",
                             "duration", "backend_support", "authorization", "semantic_correctness"]
            }),
        )],
    })
}
