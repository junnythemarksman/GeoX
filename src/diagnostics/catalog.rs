//! Stable diagnostic codes with the phase and process exit code of each.

use serde::Serialize;

/// Process exit codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum ExitCode {
    Success = 0,
    /// An unexpected failure of GeoX itself.
    Internal = 1,
    /// A syntax, binding, type, specification or command-line usage error.
    InvalidProgram = 2,
    /// Failed discovery or a capability this build does not have.
    Unsupported = 3,
    PolicyDenied = 4,
    /// A failure while reading data or executing.
    RunFailed = 5,
    /// A limit was reached or the command was canceled.
    LimitOrCanceled = 6,
    TestsFailed = 7,
}

impl From<ExitCode> for std::process::ExitCode {
    fn from(code: ExitCode) -> Self {
        Self::from(code as u8)
    }
}

/// The part of GeoX that reports a diagnostic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Cli,
    Parse,
    Bind,
    Typecheck,
    /// Opening the input data and validating its contents.
    Input,
    /// Loading the project manifest.
    Manifest,
    /// Building the logical plan.
    Plan,
    /// Checking what a run may read and write.
    Policy,
    /// Executing the plan and writing its result.
    Run,
}

/// Every code GeoX can report. A published code never changes its meaning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    /// The command line is malformed.
    CliUsage,
    /// The command is planned but this build does not implement it.
    CliNotImplemented,
    /// The source file named on the command line cannot be read.
    CliUnreadableSource,
    /// The source file cannot be replaced. It is left unchanged.
    CliUnwritableSource,
    /// `geox fmt --check` found a file that is not in the canonical layout.
    FmtNotCanonical,
    /// A builtin, stage or diagnostic lookup has no entry for this name.
    DocsUnknownName,
    /// Malformed syntax.
    ParseSyntax,
    /// A field that the schema does not declare.
    BindUnknownField,
    /// A dataset that the manifest does not declare.
    BindUnknownDataset,
    /// A function that GeoX does not define.
    BindUnknownFunction,
    /// A field name that is already taken or listed.
    BindRepeatedField,
    /// An argument name that the function does not have.
    BindUnknownArgument,
    /// A call that lacks one or more arguments.
    BindMissingArgument,
    /// A call with more positional arguments than parameters.
    BindTooManyArguments,
    /// A parameter given both by position and by name.
    BindArgumentGivenTwice,
    /// A literal outside the range its parameter accepts.
    TypeOutOfRange,
    /// A nullable value where a non-null one is required.
    TypeNullable,
    /// An operand, argument, filter or key of the wrong type.
    TypeMismatch,
    /// A value that must be known at compile time and is not.
    TypeNotConstant,
    /// An aggregate that is not the whole value of a `summarize` field.
    TypeAggregateNotAllowed,
    /// A `summarize` value that is not an aggregate.
    TypeNotAggregate,
    /// An integer constant whose value does not fit Int64.
    TypeIntegerOverflow,
    /// The input has two columns with the same name.
    SchemaDuplicateHeader,
    /// A coordinate in the input is outside its allowed range.
    DataCoordinateOutOfRange,
    /// A geographic point lies outside the Web Mercator map extent.
    DataProjectionOutOfRange,
    /// H3 boundary or area outside the supported polar domain.
    DataH3Polar,
    /// The manifest is missing, unreadable or too large.
    ManifestUnreadable,
    /// The manifest is not valid TOML.
    ManifestSyntax,
    /// A manifest key that GeoX does not define.
    ManifestUnknownKey,
    /// A required manifest key is absent.
    ManifestMissingKey,
    /// A manifest value of the wrong TOML type.
    ManifestWrongType,
    /// An unsupported language version, dataset format, field type or empty schema.
    ManifestUnsupportedValue,
    /// A policy limit outside its range.
    ManifestOutOfRange,
    /// A project, dataset or field name that is not allowed.
    ManifestInvalidName,
    /// A manifest path that is malformed or not allowed by the project or its policy.
    ManifestPath,
    /// The output fields of all stages together are too large to list.
    PlanTooLarge,
    /// A declared column is missing or cannot be read as its declared type.
    SchemaMismatch,
    /// A read or write that the policy does not allow.
    PolicyPath,
    /// The input is larger than the policy allows.
    PolicyInputSize,
    /// The engine or its worker failed while executing.
    RunFailed,
    /// The worker, DuckDB library or a required engine capability is unavailable.
    RunUnavailable,
    /// The result has more rows than the policy allows.
    RunRowLimit,
    /// The run exceeded its time or memory limit.
    RunTimeout,
    /// The program needs behavior that the language does not define yet.
    RunUnspecified,
    /// The result cannot be written. An existing file is left unchanged.
    RunOutput,
    /// The caller canceled execution before publication.
    RunCanceled,
}

impl Code {
    /// The whole catalog. Add each new code here and to the JSON schema.
    pub const ALL: [Self; 46] = [
        Self::CliUsage,
        Self::CliNotImplemented,
        Self::CliUnreadableSource,
        Self::CliUnwritableSource,
        Self::FmtNotCanonical,
        Self::DocsUnknownName,
        Self::ParseSyntax,
        Self::BindUnknownField,
        Self::BindUnknownDataset,
        Self::BindUnknownFunction,
        Self::BindRepeatedField,
        Self::BindUnknownArgument,
        Self::BindMissingArgument,
        Self::BindTooManyArguments,
        Self::BindArgumentGivenTwice,
        Self::TypeOutOfRange,
        Self::TypeNullable,
        Self::TypeMismatch,
        Self::TypeNotConstant,
        Self::TypeAggregateNotAllowed,
        Self::TypeNotAggregate,
        Self::TypeIntegerOverflow,
        Self::SchemaDuplicateHeader,
        Self::DataCoordinateOutOfRange,
        Self::DataProjectionOutOfRange,
        Self::DataH3Polar,
        Self::ManifestUnreadable,
        Self::ManifestSyntax,
        Self::ManifestUnknownKey,
        Self::ManifestMissingKey,
        Self::ManifestWrongType,
        Self::ManifestUnsupportedValue,
        Self::ManifestOutOfRange,
        Self::ManifestInvalidName,
        Self::ManifestPath,
        Self::PlanTooLarge,
        Self::SchemaMismatch,
        Self::PolicyPath,
        Self::PolicyInputSize,
        Self::RunFailed,
        Self::RunUnavailable,
        Self::RunRowLimit,
        Self::RunTimeout,
        Self::RunUnspecified,
        Self::RunOutput,
        Self::RunCanceled,
    ];

    const fn entry(self) -> (&'static str, Phase, ExitCode) {
        use ExitCode::{InvalidProgram, LimitOrCanceled, PolicyDenied, RunFailed, Unsupported};
        match self {
            Self::CliUsage => ("GX-CLI-001", Phase::Cli, InvalidProgram),
            Self::CliNotImplemented => ("GX-CLI-002", Phase::Cli, Unsupported),
            Self::CliUnreadableSource => ("GX-CLI-003", Phase::Cli, InvalidProgram),
            Self::CliUnwritableSource => ("GX-CLI-004", Phase::Cli, RunFailed),
            Self::FmtNotCanonical => ("GX-FMT-001", Phase::Cli, InvalidProgram),
            Self::DocsUnknownName => ("GX-DOCS-001", Phase::Cli, Unsupported),
            Self::ParseSyntax => ("GX-PARSE-001", Phase::Parse, InvalidProgram),
            Self::BindUnknownField => ("GX-BIND-001", Phase::Bind, InvalidProgram),
            Self::BindUnknownDataset => ("GX-BIND-002", Phase::Bind, InvalidProgram),
            Self::BindUnknownFunction => ("GX-BIND-003", Phase::Bind, InvalidProgram),
            Self::BindRepeatedField => ("GX-BIND-004", Phase::Bind, InvalidProgram),
            Self::BindUnknownArgument => ("GX-BIND-005", Phase::Bind, InvalidProgram),
            Self::BindMissingArgument => ("GX-BIND-006", Phase::Bind, InvalidProgram),
            Self::BindTooManyArguments => ("GX-BIND-007", Phase::Bind, InvalidProgram),
            Self::BindArgumentGivenTwice => ("GX-BIND-008", Phase::Bind, InvalidProgram),
            Self::TypeOutOfRange => ("GX-TYPE-001", Phase::Typecheck, InvalidProgram),
            Self::TypeNullable => ("GX-TYPE-002", Phase::Typecheck, InvalidProgram),
            Self::TypeMismatch => ("GX-TYPE-003", Phase::Typecheck, InvalidProgram),
            Self::TypeNotConstant => ("GX-TYPE-004", Phase::Typecheck, InvalidProgram),
            Self::TypeAggregateNotAllowed => ("GX-TYPE-005", Phase::Typecheck, InvalidProgram),
            Self::TypeNotAggregate => ("GX-TYPE-006", Phase::Typecheck, InvalidProgram),
            Self::TypeIntegerOverflow => ("GX-TYPE-007", Phase::Typecheck, InvalidProgram),
            Self::SchemaDuplicateHeader => ("GX-SCHEMA-001", Phase::Input, RunFailed),
            Self::DataProjectionOutOfRange => ("GX-DATA-002", Phase::Input, RunFailed),
            Self::DataH3Polar => ("GX-DATA-003", Phase::Input, RunFailed),
            Self::DataCoordinateOutOfRange => ("GX-DATA-001", Phase::Input, RunFailed),
            Self::ManifestUnreadable => ("GX-MANIFEST-001", Phase::Manifest, InvalidProgram),
            Self::ManifestSyntax => ("GX-MANIFEST-002", Phase::Manifest, InvalidProgram),
            Self::ManifestUnknownKey => ("GX-MANIFEST-003", Phase::Manifest, InvalidProgram),
            Self::ManifestMissingKey => ("GX-MANIFEST-004", Phase::Manifest, InvalidProgram),
            Self::ManifestWrongType => ("GX-MANIFEST-005", Phase::Manifest, InvalidProgram),
            Self::ManifestUnsupportedValue => ("GX-MANIFEST-006", Phase::Manifest, InvalidProgram),
            Self::ManifestOutOfRange => ("GX-MANIFEST-007", Phase::Manifest, InvalidProgram),
            Self::ManifestInvalidName => ("GX-MANIFEST-008", Phase::Manifest, InvalidProgram),
            Self::ManifestPath => ("GX-MANIFEST-009", Phase::Manifest, InvalidProgram),
            Self::PlanTooLarge => ("GX-PLAN-001", Phase::Plan, LimitOrCanceled),
            Self::SchemaMismatch => ("GX-SCHEMA-002", Phase::Input, ExitCode::RunFailed),
            Self::PolicyPath => ("GX-POLICY-001", Phase::Policy, PolicyDenied),
            Self::PolicyInputSize => ("GX-POLICY-002", Phase::Policy, LimitOrCanceled),
            Self::RunFailed => ("GX-RUN-001", Phase::Run, ExitCode::RunFailed),
            Self::RunUnavailable => ("GX-RUN-002", Phase::Run, Unsupported),
            Self::RunRowLimit => ("GX-RUN-003", Phase::Run, LimitOrCanceled),
            Self::RunTimeout => ("GX-RUN-004", Phase::Run, LimitOrCanceled),
            Self::RunUnspecified => ("GX-RUN-005", Phase::Run, Unsupported),
            Self::RunOutput => ("GX-RUN-006", Phase::Run, ExitCode::RunFailed),
            Self::RunCanceled => ("GX-RUN-007", Phase::Run, LimitOrCanceled),
        }
    }

    pub const fn as_str(self) -> &'static str {
        self.entry().0
    }

    pub const fn phase(self) -> Phase {
        self.entry().1
    }

    pub const fn exit_code(self) -> ExitCode {
        self.entry().2
    }
}
