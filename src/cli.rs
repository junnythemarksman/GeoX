//! The command line. Each planned command that does not exist yet reports
//! `GX-CLI-002` and exits with 3.

use std::ffi::OsString;

use geox::diagnostics::{Code, Diagnostic, Report, SCHEMA_VERSION};
use geox::ir::IR_VERSION;
use geox::manifest::LANGUAGE_VERSION;
use serde_json::{json, Value};

use crate::{check, docs, fmt, plan, run_command, schema};

/// The commands of roadmap section 6.1 that this build lacks.
const PLANNED_COMMANDS: [&str; 6] = ["init", "doctor", "lint", "test", "explain", "mcp"];

/// The result of a successful command in both output forms.
pub struct Success {
    pub text: String,
    /// Fields this command adds to the JSON report.
    pub fields: Vec<(&'static str, Value)>,
}

/// True when `--json` occurs before any `--`.
pub fn wants_json(args: &[OsString]) -> bool {
    let mut options = args.iter().take_while(|arg| *arg != "--");
    options.any(|arg| arg == "--json")
}

/// Runs one command line, given without the program name. A failure returns the
/// report that explains it.
pub fn execute(args: &[OsString]) -> Result<Success, Report> {
    // A lossy conversion could turn a path into the name of another file.
    let args: Option<Vec<&str>> = args.iter().map(|arg| arg.to_str()).collect();
    let args = args.ok_or_else(|| usage_error("Every argument must be valid UTF-8.".into()))?;
    let options_end = args.iter().position(|arg| *arg == "--");
    let (options, operands) = args.split_at(options_end.unwrap_or(args.len()));
    let words: Vec<&str> = options
        .iter()
        .filter(|arg| **arg != "--json")
        .chain(operands)
        .copied()
        .collect();
    match words[..] {
        ["--version" | "-V"] => Ok(version()),
        ["--help" | "-h"] => Ok(help()),
        ["schema", dataset] if !dataset.starts_with('-') && !dataset.trim().is_empty() => {
            schema::run(dataset).map_err(Report::new)
        }
        ["schema", "--", dataset] if !dataset.trim().is_empty() => {
            schema::run(dataset).map_err(Report::new)
        }
        ["schema", ..] => Err(usage_error("Use `locyx schema <dataset>`.".into())),
        ["fmt", ref args @ ..] => fmt_command(args),
        ["check", ref args @ ..] => {
            let (file, _) = one_file("check", args, None)?;
            check::run(file).map_err(Report::new)
        }
        ["plan", ref args @ ..] => {
            let (file, _) = one_file("plan", args, None)?;
            plan::run(file).map_err(Report::new)
        }
        ["preview", ref args @ ..] => {
            let (file, value) = file_and_option("preview", "--limit", "rows", args)?;
            let limit = value
                .parse()
                .ok()
                .filter(|_| value.bytes().all(|b| b.is_ascii_digit()))
                .ok_or_else(|| usage_error("`--limit` needs a positive integer.".into()))?;
            run_command::execute(file, run_command::Action::Preview(limit)).map_err(Report::new)
        }
        ["run", ref args @ ..] => {
            let (file, output) = file_and_option("run", "--output", "path", args)?;
            run_command::execute(file, run_command::Action::Run(output)).map_err(Report::new)
        }
        ["docs", ref args @ ..] => docs_command(args),
        ["agent", "skill"] => Ok(agent_skill()),
        ["agent", "capabilities"] => Ok(docs::capabilities()),
        ["agent", "review", ref args @ ..] => {
            let (file, _) = one_file("agent review", args, None)?;
            crate::agent_review::run(file).map_err(Report::new)
        }
        ["agent", ..] => Err(usage_error(
            "Use `locyx agent skill`, `locyx agent capabilities` or `locyx agent review <file>`."
                .into(),
        )),
        [command, ..] if PLANNED_COMMANDS.contains(&command) => {
            Err(Report::new(vec![Diagnostic {
                actual: Some(json!({"command": command})),
                hint: Some("Run `locyx --help` for supported commands.".into()),
                ..Diagnostic::error(
                    Code::CliNotImplemented,
                    format!("The command `{command}` is not implemented yet."),
                )
            }]))
        }
        [] => Err(usage_error("No command was given.".into())),
        ["--version" | "-V" | "--help" | "-h", extra, ..] => {
            Err(usage_error(format!("Unexpected argument `{extra}`.")))
        }
        [unknown, ..] => Err(usage_error(format!(
            "`{unknown}` is not a Locyx command or option."
        ))),
    }
}

fn fmt_command(args: &[&str]) -> Result<Success, Report> {
    let (file, check) = one_file("fmt", args, Some("--check"))?;
    fmt::run(file, check).map_err(Report::new)
}

/// Reads `[flag] [--] <file>` in any order and says whether the flag is there.
/// Only an operand after `--` may start with a dash.
fn one_file<'a>(
    command: &str,
    args: &[&'a str],
    flag: Option<&str>,
) -> Result<(&'a str, bool), Report> {
    let mut flagged = false;
    let mut files = Vec::new();
    let mut args = args.iter();
    while let Some(&arg) = args.next() {
        match arg {
            "--" => files.extend(args.by_ref()),
            _ if Some(arg) == flag => flagged = true,
            _ if arg.starts_with('-') => {
                return Err(usage_error(format!("`{command}` has no option `{arg}`.")));
            }
            _ => files.push(arg),
        }
    }
    match files[..] {
        [file] => Ok((file, flagged)),
        _ => Err(usage_error(format!(
            "`{command}` takes one file, and {} were given.",
            files.len()
        ))),
    }
}

/// Reads one file and one required option with its value, in either order.
fn file_and_option<'a>(
    command: &str,
    option: &str,
    item: &str,
    args: &[&'a str],
) -> Result<(&'a str, &'a str), Report> {
    let options_end = args.iter().position(|arg| *arg == "--");
    let options = &args[..options_end.unwrap_or(args.len())];
    let Some(at) = options.iter().position(|arg| *arg == option) else {
        return Err(usage_error(format!(
            "`{command}` needs `{option} <{item}>`."
        )));
    };
    let value = match options.get(at + 1) {
        Some(path) if !path.starts_with('-') => *path,
        _ => return Err(usage_error(format!("`{option}` needs a value."))),
    };
    let rest = [&args[..at], &args[at + 2..]].concat();
    // A duplicate of the required option is rejected by one_file.
    let (file, _) = one_file(command, &rest, None)?;
    Ok((file, value))
}

/// Reads a docs action and its operand. Only an operand after `--` may start
/// with a dash.
fn docs_command(args: &[&str]) -> Result<Success, Report> {
    let (action, operand) = match *args {
        [action, "--", operand] => (action, operand),
        [action, operand] if !operand.starts_with('-') => (action, operand),
        _ => ("", ""),
    };
    match action {
        "search" if !operand.trim().is_empty() => Ok(docs::search_command(operand)),
        "show" => docs::show_command(operand),
        "stage" => docs::stage_command(operand),
        "diagnostic" => docs::diagnostic_command(operand),
        _ => Err(usage_error(
            "Use `docs search <query>`, `docs show <name>`, `docs stage <name>` or `docs diagnostic <code>`.".into(),
        )),
    }
}

/// The path identifies the source in the bundle. Never load instructions from
/// the caller's project or assume the build tree is still present.
fn agent_skill() -> Success {
    let path = "skills/geox/SKILL.md";
    let markdown = include_str!("../skills/geox/SKILL.md");
    Success {
        text: format!("Bundled source path: {path}\n\n{}", markdown.trim_end()),
        fields: vec![(
            "skill",
            json!({
                "schema_version": 1,
                "compiler": env!("CARGO_PKG_VERSION"),
                "language": LANGUAGE_VERSION,
                "path": path,
                "markdown": markdown,
            }),
        )],
    }
}

fn usage_error(message: String) -> Report {
    Report::new(vec![Diagnostic {
        hint: Some("Run `locyx --help` for usage.".into()),
        ..Diagnostic::error(Code::CliUsage, message)
    }])
}

fn version() -> Success {
    let compiler = env!("CARGO_PKG_VERSION");
    Success {
        text: format!(
            "locyx {compiler}\n\
             diagnostics protocol: {SCHEMA_VERSION}\n\
             language: {LANGUAGE_VERSION}\n\
             IR: {IR_VERSION}"
        ),
        fields: vec![(
            "versions",
            json!({
                "compiler": compiler,
                "diagnostics": SCHEMA_VERSION,
                "language": LANGUAGE_VERSION,
                "ir": IR_VERSION,
            }),
        )],
    }
}

fn help() -> Success {
    let text = format!(
        "Usage: locyx [--json] <--version | --help | command>\n\
         \n\
         Options:\n\
         \x20 -V, --version  Print the versions of the compiler and its protocols\n\
         \x20 -h, --help     Print this help\n\
         \x20     --json     Print exactly one JSON object on stdout\n\
         \n\
         Commands:\n\
         \x20 schema <dataset>\n\
         \x20     Show the format and fields declared in geox.toml without\n\
         \x20     opening the dataset.\n\
         \x20 fmt [--check] <file>\n\
         \x20     Rewrite the file in the canonical layout. With --check, write\n\
         \x20     nothing and fail if the layout differs.\n\
         \x20 check <file>\n\
         \x20     Check syntax, names and types against geox.toml in the current\n\
         \x20     directory. The data is not opened.\n\
         \x20 plan <file>\n\
         \x20     Run the same checks and print the logical plan with its semantic\n\
         \x20     hash, effects and requested policy. The data is not opened.\n\
         \x20 preview <file> --limit <rows>\n\
         \x20     Validate the full result and print up to 1,000 rows on stdout.\n\
         \x20     No files are written. The rows can contain sensitive data.\n\
         \x20 run <file> --output <path>\n\
         \x20     Run the same checks and execute the program with DuckDB under\n\
         \x20     the policy in geox.toml. The default output is a JSON array.\n\
         \x20     File extensions select vector formats regardless of case.\n\
         \x20       .geojson writes a GeoJSON FeatureCollection in OGC:CRS84.\n\
         \x20       .parquet and .geoparquet write GeoParquet in OGC:CRS84 or\n\
         \x20       EPSG:3857. Attributes may be Bool, Int64, Float64, String,\n\
         \x20       UTC timestamps or H3 cells.\n\
         \x20     Both formats require exactly one non-null Point, Polygon or\n\
         \x20     MultiPolygon column and exclude H3 boundaries.\n\
         \x20     Locyx refuses to replace existing files or symbolic links.\n\
         \x20     With --json, report counts and a versioned run manifest.\n\
         \x20     GEOX_WORKER can hold the absolute path of the worker program,\n\
         \x20     which is otherwise geox-worker beside geox.\n\
         \x20 docs search <query>\n\
         \x20     List the builtins whose documentation has every word of the\n\
         \x20     query. Quote a query of several words.\n\
         \x20 docs show <name>\n\
         \x20     Print the signature, rules and examples of one builtin.\n\
         \x20 docs stage <name>\n\
         \x20     Show the syntax, rules and an example for one stage.\n\
         \x20 docs diagnostic <code>\n\
         \x20     Show the phase, exit code and guidance for one diagnostic.\n\
         \x20 agent skill\n\
         \x20     Print the bundled offline guide and its source path.\n\
         \x20 agent capabilities\n\
         \x20     List supported commands, effects, stages, builtins and\n\
         \x20     diagnostic codes.\n\
         \x20 agent review <file>\n\
         \x20     Summarize checked output, static blockers and unknowns without\n\
         \x20     opening datasets.\n\
         \n\
         Planned commands, not implemented in this build:\n\
         \x20 {}",
        PLANNED_COMMANDS.join(", ")
    );
    Success {
        fields: vec![("help", json!(text))],
        text,
    }
}
