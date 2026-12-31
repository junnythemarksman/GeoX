//! The command line. No compiler command exists yet, so each one reports
//! `GX-CLI-002` and exits with 3.

use geox::diagnostics::{Code, Diagnostic, Report, SCHEMA_VERSION};
use serde_json::{json, Value};

/// The commands of roadmap section 6.1.
const PLANNED_COMMANDS: [&str; 14] = [
    "init", "doctor", "docs", "schema", "fmt", "check", "lint", "plan", "test", "preview", "run",
    "explain", "agent", "mcp",
];

/// The result of a successful command in both output forms.
pub struct Success {
    pub text: String,
    /// The name and value of the field this command adds to the JSON report.
    pub field: (&'static str, Value),
}

/// True when `--json` occurs before any `--`.
pub fn wants_json(args: &[String]) -> bool {
    let mut options = args.iter().take_while(|arg| *arg != "--");
    options.any(|arg| arg == "--json")
}

/// Runs one command line, given without the program name. A failure returns the
/// report that explains it.
pub fn execute(args: &[String]) -> Result<Success, Report> {
    let words: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|arg| *arg != "--json")
        .collect();
    match words[..] {
        ["--version" | "-V"] => Ok(version()),
        ["--help" | "-h"] => Ok(help()),
        [command, ..] if PLANNED_COMMANDS.contains(&command) => {
            Err(Report::new(vec![Diagnostic {
                actual: Some(json!({"command": command})),
                hint: Some("This build supports only --version and --help.".into()),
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
         Planned commands, not implemented in this build:\n\
         \x20 {}",
        PLANNED_COMMANDS.join(", ")
    );
    Success {
        field: ("help", json!(text)),
        text,
    }
}
