mod agent_review;
mod check;
mod cli;
mod docs;
mod fmt;
mod plan;
mod run_command;
mod schema;

use std::ffi::OsString;
use std::io::{self, Write};
use std::process;

use geox::diagnostics::{ExitCode, Report};
use serde_json::{Map, Value};

fn main() -> process::ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    run(&args)
        // The output stream failed, so the exit code is all that is left.
        .unwrap_or(ExitCode::Internal)
        .into()
}

/// Executes the command and prints its result. In JSON mode stdout gets one
/// object. In text mode stdout gets the result or stderr gets the diagnostics.
fn run(args: &[OsString]) -> io::Result<ExitCode> {
    let (report, success) = match cli::execute(args) {
        Ok(success) => (Report::new(Vec::new()), Some(success)),
        Err(report) => (report, None),
    };
    if cli::wants_json(args) {
        let added: Map<String, Value> = success
            .into_iter()
            .flat_map(|s| s.fields)
            .map(|(name, value)| (name.to_owned(), value))
            .collect();
        print_json(&report, added)?;
    } else if let Some(success) = success {
        writeln!(io::stdout(), "{}", success.text)?;
    } else {
        for diagnostic in report.diagnostics() {
            writeln!(io::stderr(), "{diagnostic}")?;
        }
    }
    Ok(report.exit_code())
}

/// Prints the report on one line, followed by the fields the command added.
fn print_json(report: &Report, added: Map<String, Value>) -> io::Result<()> {
    #[derive(serde::Serialize)]
    struct Output<'a> {
        #[serde(flatten)]
        report: &'a Report,
        #[serde(flatten)]
        added: Map<String, Value>,
    }
    let json = serde_json::to_string(&Output { report, added })?;
    writeln!(io::stdout(), "{json}")
}
