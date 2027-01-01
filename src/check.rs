//! `geox check`: static checks of one source file.

use std::path::Path;

use geox::diagnostics::Diagnostic;
use geox::manifest::Manifest;
use geox::semantics::{check, OutputField, Program};
use geox::syntax::lexer::decode;
use geox::syntax::parser::parse;
use serde_json::json;

use crate::cli::Success;
use crate::fmt::read_source;

/// The checked `file` and the `geox.toml` in the current directory. Syntax errors
/// come alone, and so do manifest errors. No dataset is opened.
pub fn load(file: &str) -> Result<(Program, Manifest), Vec<Diagnostic>> {
    load_source(file).map(|(program, manifest, _)| (program, manifest))
}

/// Returns the exact bytes that were checked so a run never reopens the source.
pub fn load_source(file: &str) -> Result<(Program, Manifest, Vec<u8>), Vec<Diagnostic>> {
    let (_, bytes) = read_source(file)?;
    let source = decode(&bytes, file).map_err(|error| vec![error])?;
    let syntax = parse(source, file)?;
    let manifest = geox::manifest::load(Path::new("geox.toml"))?;
    let program = check(&syntax, &manifest, file)?;
    Ok((program, manifest, bytes))
}

/// Lists the fields that the program returns.
pub fn run(file: &str) -> Result<Success, Vec<Diagnostic>> {
    let (program, _) = load(file)?;
    let output: Vec<(&str, String)> = program
        .output
        .iter()
        .map(|&OutputField { field, ty }| (program.field(field).name.as_str(), ty.to_string()))
        .collect();
    let mut text = format!("`{file}` is valid. Its output has these fields:");
    for (name, ty) in &output {
        text.push_str(&format!("\n  {name}: {ty}"));
    }
    let output: Vec<_> = output
        .iter()
        .map(|(name, ty)| json!({"name": name, "type": ty}))
        .collect();
    Ok(Success {
        text,
        fields: vec![(
            "check",
            json!({"file": file, "dataset": program.dataset, "output": output}),
        )],
    })
}
