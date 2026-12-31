//! The semantic hash. spec/plan.md defines it independently of this code.

use std::fmt::Write;

use serde_json::Value;
use sha2::{Digest, Sha256};

use super::Ir;

/// The keys of the JSON form that say where something stands and not what it
/// means. All keys of the form are fixed names, so no name that a user chose can
/// match. A key added later is hashed unless it is listed here, because an
/// unneeded difference is safer than a missed one.
const EXCLUDED_KEYS: [&str; 4] = ["id", "input", "root", "span"];

impl Ir {
    /// `sha256:` and 64 lowercase hexadecimal digits over the canonical form.
    /// Takes O(n) time and space for an IR of size n.
    ///
    /// Equal hashes mean equal programs. Different hashes do not prove that the
    /// meaning differs.
    pub fn semantic_hash(&self) -> String {
        let json = serde_json::to_value(self).expect("every key of the IR is a string");
        let mut canonical = String::new();
        write_canonical(&json, &mut canonical);
        let mut hash = "sha256:".to_owned();
        for byte in Sha256::digest(canonical) {
            write!(hash, "{byte:02x}").expect("a String accepts every write");
        }
        hash
    }
}

/// Appends `value` as JSON without whitespace, with the keys sorted and with
/// each float as `f` and the 16 hexadecimal digits of its IEEE 754 bits.
fn write_canonical(value: &Value, out: &mut String) {
    match value {
        Value::Object(object) => {
            let mut entries: Vec<_> = object
                .iter()
                .filter(|(key, _)| !EXCLUDED_KEYS.contains(&key.as_str()))
                .collect();
            entries.sort_unstable_by_key(|(key, _)| *key);
            out.push('{');
            for (index, (key, value)) in entries.into_iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                // The keys are plain words, so none needs an escape.
                out.push('"');
                out.push_str(key);
                out.push_str("\":");
                write_canonical(value, out);
            }
            out.push('}');
        }
        Value::Array(values) => {
            out.push('[');
            for (index, value) in values.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_canonical(value, out);
            }
            out.push(']');
        }
        scalar => write_scalar(scalar, out),
    }
}

/// Kept apart so that its locals do not enlarge each recursive stack frame.
fn write_scalar(value: &Value, out: &mut String) {
    let written = match value.as_f64() {
        // A decimal form would depend on the printer.
        Some(float) if value.is_f64() => write!(out, "f{:016x}", float.to_bits()),
        _ => write!(out, "{value}"),
    };
    written.expect("a String accepts every write");
}
