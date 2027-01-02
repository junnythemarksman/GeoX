//! The catalog supplies the code, phase and exit status. Match exhaustively
//! so a new diagnostic needs guidance before the CLI builds.

use geox::diagnostics::{Code, Report};
use serde_json::json;

use super::{unknown_topic, DOCS_VERSION};
use crate::cli::Success;

pub fn diagnostic_command(name: &str) -> Result<Success, Report> {
    let code = Code::ALL
        .into_iter()
        .find(|code| code.as_str() == name)
        .ok_or_else(|| unknown_topic("diagnostic", name))?;
    let (condition, guidance) = reference(code);
    let exit_code = code.exit_code() as u8;
    let phase = json!(code.phase());
    Ok(Success {
        text: format!(
            "{name}  {}  exit {exit_code}\n{condition}\n{guidance}",
            phase.as_str().unwrap()
        ),
        fields: vec![(
            "docs",
            json!({
                "schema_version": DOCS_VERSION,
                "diagnostic": {
                    "code": code.as_str(),
                    "phase": phase,
                    "exit_code": exit_code,
                    "condition": condition,
                    "guidance": guidance,
                },
            }),
        )],
    })
}

fn reference(code: Code) -> (&'static str, &'static str) {
    match code {
        Code::CliUsage => (
            "The command line is malformed.",
            "Check the arguments and option values against `geox --help`.",
        ),
        Code::CliNotImplemented => (
            "This build lacks the requested command.",
            "Consult `geox agent capabilities` for implemented commands.",
        ),
        Code::CliUnreadableSource => (
            "GeoX could not read the source.",
            "Verify the intended file, path and read access with the owner.",
        ),
        Code::CliUnwritableSource => (
            "GeoX could not replace the source.",
            "Preserve the original. Check the destination and write authorization before retrying.",
        ),
        Code::FmtNotCanonical => (
            "The source differs from canonical formatting.",
            "Review the change on a working copy. `geox fmt` without --check rewrites the file.",
        ),
        Code::DocsUnknownName => (
            "No documentation entry matches the name.",
            "Use the exact spelling and case from `geox agent capabilities`.",
        ),
        Code::ParseSyntax => (
            "The source has invalid syntax.",
            "Inspect the reported span and preceding tokens. Compare the enclosing stage with `geox docs stage <name>`.",
        ),
        Code::BindUnknownField => (
            "A field is unavailable at this stage.",
            "Check spelling, case and the fields retained by earlier select and summarize stages.",
        ),
        Code::BindUnknownDataset => (
            "A dataset is absent from the manifest.",
            "Check the project directory and exact dataset name in geox.toml.",
        ),
        Code::BindUnknownFunction => (
            "The function name is unknown.",
            "Use `geox docs search <query>` to find available functions. Check their semantics before substituting one.",
        ),
        Code::BindRepeatedField => (
            "A field name is already taken or listed twice.",
            "Check each output name and key. Give distinct values distinct names.",
        ),
        Code::BindUnknownArgument => (
            "The call names an unknown argument.",
            "Compare the parameter spelling with `geox docs show <name>`.",
        ),
        Code::BindMissingArgument => (
            "A required argument is missing.",
            "Check the signature and confirm the intended value. Never guess a resolution, duration or coordinate.",
        ),
        Code::BindTooManyArguments => (
            "The call has too many positional arguments.",
            "Match each intended value to a parameter in the documented signature.",
        ),
        Code::BindArgumentGivenTwice => (
            "A parameter is supplied more than once.",
            "Map positional and named arguments to the signature. Resolve conflicting values with the author.",
        ),
        Code::TypeOutOfRange => (
            "A constant falls outside the parameter's range.",
            "Verify units, coordinate order and the intended granularity against the signature. Never clamp values.",
        ),
        Code::TypeNullable => (
            "A nullable argument must be non-null here.",
            "Confirm the missing-data policy. Only if dropping rows is intended, use an earlier filter is_present(field).",
        ),
        Code::TypeMismatch => (
            "A value, key or expression has the wrong type.",
            "Compare expected and actual types. Verify the source schema, CRS and units before any conversion.",
        ),
        Code::TypeNotConstant => (
            "An argument must be a compile-time integer constant.",
            "Check the intended value and range. A field derived from a literal still counts as a field.",
        ),
        Code::TypeAggregateNotAllowed => (
            "An aggregate occurs outside a complete summarize assignment.",
            "Check the intended grouping and use the aggregate as the entire value in summarize.",
        ),
        Code::TypeNotAggregate => (
            "A summarize assignment requires an aggregate.",
            "Review the grouping keys and measure. count() measures rows, including duplicates.",
        ),
        Code::TypeIntegerOverflow => (
            "An integer constant overflows Int64.",
            "Check each intermediate value and unit. Avoid rounding or truncating the result.",
        ),
        Code::SchemaDuplicateHeader => (
            "Input column names repeat.",
            "Have the source owner disambiguate the columns and verify their mapping before retrying.",
        ),
        Code::DataCoordinateOutOfRange => (
            "A coordinate is non-finite or outside its valid range.",
            "Verify source CRS, axis order and units privately. Never silently swap, drop or clamp coordinates.",
        ),
        Code::DataProjectionOutOfRange => (
            "A point is outside the supported Web Mercator extent.",
            "Check the geographic domain with the owner before changing projection or coverage. Never clip latitude silently.",
        ),
        Code::DataH3Polar => (
            "An H3 area or boundary exceeds its supported polar domain.",
            "Review the cell centre and resolution. Confirm any change of domain or resolution with the owner.",
        ),
        Code::ManifestUnreadable => (
            "GeoX could not load geox.toml.",
            "Verify the working directory, manifest path, size and authorized access.",
        ),
        Code::ManifestSyntax => (
            "The manifest is invalid UTF-8 or TOML.",
            "Check syntax near the span, including duplicate keys and table headings.",
        ),
        Code::ManifestUnknownKey => (
            "The manifest contains an unknown key.",
            "Check spelling and the enclosing table. Preserve intended policy restrictions.",
        ),
        Code::ManifestMissingKey => (
            "The manifest lacks a required key.",
            "Confirm the required value with the project owner before editing the manifest.",
        ),
        Code::ManifestWrongType => (
            "A manifest value has the wrong TOML type.",
            "Match the expected type and verify that the value retains its meaning.",
        ),
        Code::ManifestUnsupportedValue => (
            "The language version, format, field type or schema is unsupported.",
            "Check the toolchain version and authoritative metadata. Never relabel data to pass validation.",
        ),
        Code::ManifestOutOfRange => (
            "A requested policy limit is out of range.",
            "Confirm units and obtain an approved value within the supported bounds.",
        ),
        Code::ManifestInvalidName => (
            "A project, dataset or field name is invalid.",
            "Check naming rules and confirm the mapping to the dataset before renaming.",
        ),
        Code::ManifestPath => (
            "A manifest path is invalid or outside the requested scope.",
            "Inspect actual.problem and verify the intended project-relative path. Keep the approved roots intact.",
        ),
        Code::PlanTooLarge => (
            "The combined schemas of all stages exceed the plan size limit.",
            "Review field usage. Project away unused fields early only if the result and validation semantics are preserved.",
        ),
        Code::SchemaMismatch => (
            "The input does not match the declared schema.",
            "Compare authorized metadata with the declaration, including nullability and CRS. Keep raw rows private.",
        ),
        Code::PolicyPath => (
            "A read or write is outside the effective grant.",
            "Stop and verify the authorized source and destination with the operator. Never widen policy to force a run.",
        ),
        Code::PolicyInputSize => (
            "Input exceeds the allowed size.",
            "Verify the total authorized input size and budget. Preview still reads the full input.",
        ),
        Code::RunFailed => (
            "Execution failed.",
            "Inspect the diagnostic privately. Reproduce with synthetic data before sharing details or retrying.",
        ),
        Code::RunUnavailable => (
            "A worker or required engine capability is unavailable.",
            "Verify the trusted matching CLI, worker and local dependencies. Retain sandbox protections.",
        ),
        Code::RunRowLimit => (
            "The full result exceeds the permitted row count.",
            "Check group and join cardinality. Preview limits display only. Confirm any aggregation change with the owner.",
        ),
        Code::RunTimeout => (
            "Execution reached a time or memory limit.",
            "Review query size and approved budgets with the operator before retrying.",
        ),
        Code::RunUnspecified => (
            "Execution depends on behavior the language leaves unspecified.",
            "Inspect unspecified on each plan node. Confirm intended null, arithmetic or ordering semantics before revising.",
        ),
        Code::RunOutput => (
            "The result could not be written.",
            "Verify the output format, limits and authorized destination. Use a fresh name and preserve existing files.",
        ),
        Code::RunCanceled => (
            "The caller canceled execution before publication.",
            "Respect cancellation. Confirm authorization before starting a new run.",
        ),
    }
}
