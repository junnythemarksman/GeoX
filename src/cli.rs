//! The command line. Each planned command that does not exist yet reports
//! `GX-CLI-002` and exits with 3.

use std::ffi::OsString;

use geox::diagnostics::{Code, Diagnostic, Report, SCHEMA_VERSION};
use serde_json::{json, Value};

use crate::{docs, fmt};

/// The commands of roadmap section 6.1 that this build lacks.
const PLANNED_COMMANDS: [&str; 12] = [
    "init", "doctor", "schema", "check", "lint", "plan", "test", "preview", "run", "explain",
    "agent", "mcp",
];

/// The result of a successful command in both output forms.
pub struct Success {
    pub text: String,
    /// The name and value of the field this command adds to the JSON report.
    pub field: (&'static str, Value),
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
        ["fmt", ref args @ ..] => fmt_command(args),
        ["docs", ref args @ ..] => docs_command(args),
        [command, ..] if PLANNED_COMMANDS.contains(&command) => {
            Err(Report::new(vec![Diagnostic {
                actual: Some(json!({"command": command})),
                hint: Some("This build supports only --version, --help, fmt and docs.".into()),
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
            "`{unknown}` is not a GeoX command or option."
        ))),
    }
}

/// Reads `[--check] [--] <file>` in any order. Only an operand after `--` may
/// start with a dash.
fn fmt_command(args: &[&str]) -> Result<Success, Report> {
    let mut check = false;
    let mut files = Vec::new();
    let mut args = args.iter();
    while let Some(&arg) = args.next() {
        match arg {
            "--" => files.extend(args.by_ref()),
            "--check" => check = true,
            _ if arg.starts_with('-') => {
                return Err(usage_error(format!("`fmt` has no option `{arg}`.")));
            }
            _ => files.push(arg),
        }
    }
    match files[..] {
        [file] => fmt::run(file, check).map_err(Report::new),
        _ => Err(usage_error(format!(
            "`fmt` takes one file, and {} were given.",
            files.len()
        ))),
    }
}

/// Reads `search [--] <query>` or `show [--] <name>`. Only an operand after
/// `--` may start with a dash.
fn docs_command(args: &[&str]) -> Result<Success, Report> {
    let (action, operand) = match *args {
        [action, "--", operand] => (action, operand),
        [action, operand] if !operand.starts_with('-') => (action, operand),
        _ => ("", ""),
    };
    match action {
        "search" if !operand.trim().is_empty() => Ok(docs::search_command(operand)),
        "show" => docs::show_command(operand),
        _ => Err(usage_error(
            "`docs` takes `search` and one query that is not blank, or `show` and one name.".into(),
        )),
    }
}

fn usage_error(message: String) -> Report {
    Report::new(vec![Diagnostic {
        hint: Some("Run `geox --help` for usage.".into()),
        ..Diagnostic::error(Code::CliUsage, message)
    }])
}

fn version() -> Success {
    let compiler = env!("CARGO_PKG_VERSION");
    Success {
        text: format!(
            "geox {compiler}\n\
             diagnostics protocol: {SCHEMA_VERSION}\n\
             language: not implemented\n\
             IR: not implemented"
        ),
        field: (
            "versions",
            json!({
                "compiler": compiler,
                "diagnostics": SCHEMA_VERSION,
                "language": null,
                "ir": null,
            }),
        ),
    }
}

fn help() -> Success {
    let text = format!(
        "Usage: geox [--json] <--version | --help | command>\n\
         \n\
         Options:\n\
         \x20 -V, --version  Print the versions of the compiler and its protocols\n\
         \x20 -h, --help     Print this help\n\
         \x20     --json     Print exactly one JSON object on stdout\n\
         \n\
         Commands:\n\
         \x20 fmt [--check] <file>\n\
         \x20     Rewrite the file in the canonical layout. With --check, write\n\
         \x20     nothing and fail if the layout differs.\n\
         \x20 docs search <query>\n\
         \x20     List the builtins whose documentation has every word of the\n\
         \x20     query. Quote a query of several words.\n\
         \x20 docs show <name>\n\
         \x20     Print the signature, rules and examples of one builtin.\n\
         \n\
         Planned commands, not implemented in this build:\n\
         \x20 {}",
        PLANNED_COMMANDS.join(", ")
    );
    Success {
        field: ("help", json!(text)),
        text,
    }
}
