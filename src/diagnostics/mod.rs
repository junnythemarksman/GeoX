//! The diagnostic protocol: what every GeoX command reports and how it exits.
//!
//! `spec/schemas/diagnostics-v1.json` describes the JSON form. New codes,
//! phases and fields may be added without a new [`SCHEMA_VERSION`], so
//! consumers must ignore fields they do not know. Removing a field or changing
//! its meaning requires a new version.

mod catalog;
mod position;

use std::fmt;

use serde::ser::SerializeStruct;
use serde::{Serialize, Serializer};
use serde_json::Value;

pub use catalog::{Code, ExitCode, Phase};
pub use position::{LineIndex, Position, Span};

/// Version of the JSON report shape.
pub const SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// The command failed.
    Error,
    /// Advice that does not change the outcome.
    Warning,
}

/// A span in a named source file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Location {
    /// The path as the user gave it.
    pub file: String,
    #[serde(flatten)]
    pub span: Span,
}

/// One finding. Tools act on `code` and the structured fields and never on the
/// wording of `message` or `hint`.
///
/// Fields that do not apply serialize as `null`, so the set of keys is fixed.
/// No field may hold raw input data, because reports reach logs and agents.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Diagnostic {
    /// Serializes as both `code` and `phase`, since the code fixes the phase.
    #[serde(flatten, serialize_with = "serialize_code_and_phase")]
    pub code: Code,
    pub severity: Severity,
    pub message: String,
    pub span: Option<Location>,
    /// What the compiler accepts here, as a JSON object.
    pub expected: Option<Value>,
    /// What it found instead, as a JSON object.
    pub actual: Option<Value>,
    pub hint: Option<String>,
    pub fixes: Vec<Fix>,
}

impl Diagnostic {
    /// An error with no span, details, hint or fixes.
    pub fn error(code: Code, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: Severity::Error,
            message: message.into(),
            span: None,
            expected: None,
            actual: None,
            hint: None,
            fixes: Vec::new(),
        }
    }
}

fn serialize_code_and_phase<S: Serializer>(code: &Code, serializer: S) -> Result<S::Ok, S::Error> {
    let mut fields = serializer.serialize_struct("Code", 2)?;
    fields.serialize_field("code", code.as_str())?;
    fields.serialize_field("phase", &code.phase())?;
    fields.end()
}

/// The text form for people. Its wording is not part of the protocol.
impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let severity = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        write!(f, "{severity}[{}]: {}", self.code.as_str(), self.message)?;
        if let Some(Location { file, span }) = &self.span {
            write!(f, "\n  at {file}, bytes {}..{}", span.start(), span.end())?;
        }
        if let Some(hint) = &self.hint {
            write!(f, "\n  hint: {hint}")?;
        }
        Ok(())
    }
}

/// A proposed source change. A tool applies all of its edits or none.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Fix {
    pub description: String,
    /// `sha256:` and 64 lowercase hexadecimal digits over the bytes of the
    /// file that the edits apply to. A tool must not apply the fix to a file
    /// with another digest.
    pub source_digest: String,
    /// True only when the program means the same before and after the fix.
    pub semantics_preserving: bool,
    /// Edits of one file, ordered by start offset and not overlapping. All
    /// offsets refer to the file before any edit.
    pub edits: Vec<Edit>,
}

/// Replaces the text of `span`. An empty span inserts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Edit {
    pub span: Location,
    pub replacement: String,
}

/// The JSON object a command prints. A command may add its own fields.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Report {
    schema_version: u32,
    ok: bool,
    diagnostics: Vec<Diagnostic>,
}

impl Report {
    /// The report is `ok` when no diagnostic is an error.
    pub fn new(diagnostics: Vec<Diagnostic>) -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            ok: diagnostics.iter().all(|d| d.severity != Severity::Error),
            diagnostics,
        }
    }

    pub fn ok(&self) -> bool {
        self.ok
    }

    pub fn diagnostics(&self) -> &[Diagnostic] {
        &self.diagnostics
    }

    /// The exit code of the first error, or success when there is none.
    pub fn exit_code(&self) -> ExitCode {
        self.diagnostics
            .iter()
            .find(|d| d.severity == Severity::Error)
            .map_or(ExitCode::Success, |d| d.code.exit_code())
    }
}
