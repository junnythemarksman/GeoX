//! `geox plan`: the logical plan of one source file, described in spec/plan.md.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use geox::diagnostics::Diagnostic;
use geox::ir::{lower, Effect, Ir, Operation};
use geox::semantics::ValueType;
use serde_json::json;

use crate::check;
use crate::cli::Success;

/// What a plan cannot say, because it opens no data and asks no backend.
const UNKNOWNS: [&str; 6] = [
    "dataset_availability",
    "input_bytes",
    "input_rows",
    "output_rows",
    "duration",
    "backend_support",
];

/// Plans `file` with the checks and the errors of `geox check`.
pub fn run(file: &str) -> Result<Success, Vec<Diagnostic>> {
    let (program, manifest) = check::load(file)?;
    let ir = lower(&program, &manifest, file)?;
    let hash = ir.semantic_hash();
    let effects: BTreeSet<Effect> = ir.nodes.iter().flat_map(|n| &n.effects).copied().collect();
    let effects: Vec<&str> = effects.into_iter().map(Effect::name).collect();

    let terms = manifest.policy.terms();
    let read_roots = relative(&terms.read_roots);
    let write_roots = relative(&terms.write_roots);
    let text = format!(
        "Plan of `{file}`\n\
         semantic hash: {hash}\n\
         {}\n\
         effects: {}\n\
         requested policy, not granted:\n\
         \x20 read roots: {}\n\
         \x20 write roots: {}\n\
         \x20 network: {}\n\
         \x20 max input bytes: {}\n\
         \x20 max output rows: {}\n\
         \x20 timeout in ms: {}\n\
         unknown: {}",
        nodes_text(&ir),
        effects.join(", "),
        read_roots.join(", "),
        write_roots.join(", "),
        terms.network,
        terms.max_input_bytes,
        terms.max_output_rows,
        terms.timeout_ms,
        UNKNOWNS.join(", ")
    );
    Ok(Success {
        text,
        fields: vec![(
            "plan",
            json!({
                "file": file,
                "semantic_hash": hash,
                "ir": ir,
                "effects": effects,
                "requested_policy": {
                    "granted": false,
                    "read_roots": read_roots,
                    "write_roots": write_roots,
                    "network": terms.network,
                    "max_input_bytes": terms.max_input_bytes,
                    "max_output_rows": terms.max_output_rows,
                    "timeout_ms": terms.timeout_ms,
                },
                "unknowns": UNKNOWNS,
            }),
        )],
    })
}

/// The resolved roots relative to the project directory, which holds them all
/// and is the current one. Control characters are escaped, and a path that is
/// not UTF-8 is shown approximately.
fn relative(roots: &[PathBuf]) -> Vec<String> {
    let project = fs::canonicalize(".").unwrap_or_default();
    let shown = |root: &PathBuf| {
        let root = root.strip_prefix(&project).unwrap_or(root);
        if root == Path::new("") {
            return ".".to_owned();
        }
        root.to_string_lossy().escape_debug().to_string()
    };
    roots.iter().map(shown).collect()
}

fn nodes_text(ir: &Ir) -> String {
    let mut lines = Vec::new();
    for node in &ir.nodes {
        let detail = match &node.operation {
            Operation::Scan { dataset, .. } => format!(" {dataset}"),
            Operation::SpatialJoin {
                zones_3857: geox::spatial::ZoneSource::Dataset(right),
                ..
            } => format!(" {}", right.dataset),
            Operation::Derive { field, .. } => format!(" {}", field.name),
            _ => String::new(),
        };
        let (start, end) = (node.span.start(), node.span.end());
        let name = node.operation.name();
        lines.push(format!("{} {name}{detail}, bytes {start}..{end}", node.id));
        let output = node.output.iter().map(|output| {
            let (ty, nullable) = (output.ty, output.nullable);
            format!("{}: {}", output.field.name, ValueType { ty, nullable })
        });
        lines.push(format!(
            "  output: {}",
            output.collect::<Vec<_>>().join(", ")
        ));
        if !node.unspecified.is_empty() {
            let open: Vec<&str> = node.unspecified.iter().map(|u| u.name()).collect();
            lines.push(format!("  unspecified: {}", open.join(", ")));
        }
    }
    lines.join("\n")
}
