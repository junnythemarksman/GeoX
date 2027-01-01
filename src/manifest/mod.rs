//! The project manifest `geox.toml`, described in spec/manifest.md.
//!
//! [`load`] reads the manifest alone. It never opens a dataset and does not
//! need one to exist, so static checks run while the data is unavailable.

mod policy;

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read};
use std::ops::Range;
use std::path::{Path, PathBuf};

use serde::Serialize;
use serde_json::{json, Value};
use toml::de::{DeTable, DeValue};
use toml::Spanned;

use crate::diagnostics::{Code, Diagnostic, Location, Span};
use crate::syntax::lexer::lex;
use crate::syntax::token::TokenKind;

pub(crate) use policy::{resolve, resolve_output};
use policy::{resolve_in_project, PathProblem};
pub use policy::{GrantedPolicy, OperatorGrant, PolicyTerms, RequestedPolicy};

/// The language version that a manifest must name.
pub const LANGUAGE_VERSION: &str = "0.1";

/// The size limit of a manifest. It bounds the work a hostile file can cause.
pub const MAX_MANIFEST_BYTES: u64 = 1024 * 1024;

/// A valid manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub project_name: String,
    /// In the order of the file, with unique names.
    pub datasets: Vec<Dataset>,
    /// A request only. See [`RequestedPolicy::intersect`].
    pub policy: RequestedPolicy,
}

impl Manifest {
    pub fn dataset(&self, name: &str) -> Option<&Dataset> {
        self.datasets.iter().find(|dataset| dataset.name == name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dataset {
    /// An identifier of the GeoX grammar.
    pub name: String,
    /// Absolute, and inside a requested read root when the manifest was loaded.
    /// The file may be missing. Check the path again before opening it.
    pub path: PathBuf,
    /// The original path, including links and any trailing separators.
    pub(crate) declared_path: PathBuf,
    pub format: Format,
    /// One or more declared fields in the order of the file, with unique names.
    pub schema: Vec<Field>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Format {
    Csv,
    Parquet,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    /// An identifier of the GeoX grammar.
    pub name: String,
    pub scalar: ScalarType,
    /// True for a type written with `?`.
    pub nullable: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScalarType {
    Bool,
    Int64,
    Float64,
    String,
    Point,
    WebMercator,
}

/// Loads and validates the manifest at `path`. Its directory is the project
/// directory, and every path in the manifest is relative to it.
///
/// Errors are ordered by start offset, with errors that have no span first.
/// Every error exits with 2. Invalid TOML is reported alone.
pub fn load(path: &Path) -> Result<Manifest, Vec<Diagnostic>> {
    let file = path.to_string_lossy();
    let (project, bytes) = read(path).map_err(|reason| {
        vec![Diagnostic::error(
            Code::ManifestUnreadable,
            format!("The manifest cannot be read: {reason}."),
        )]
    })?;
    let mut loader = Loader {
        file: &file,
        project,
        diagnostics: Vec::new(),
    };
    let manifest = loader.document(&bytes);
    let mut diagnostics = loader.diagnostics;
    match manifest {
        Some(manifest) if diagnostics.is_empty() => Ok(manifest),
        _ => {
            diagnostics.sort_by_key(|d| d.span.as_ref().map(|location| location.span.start()));
            Err(diagnostics)
        }
    }
}

/// The canonical project directory and the bytes of the manifest. The error
/// says why there are none.
fn read(path: &Path) -> Result<(PathBuf, Vec<u8>), String> {
    let describe = |error: io::Error| error.kind().to_string();
    // The project is where geox.toml was requested, even if it is a link.
    let directory = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let project = directory.canonicalize().map_err(describe)?;
    let resolved = path.canonicalize().map_err(describe)?;
    if !resolved.starts_with(&project) {
        return Err("it leads outside the project directory".into());
    }
    // Opening a pipe could block forever, so look before opening.
    if !fs::metadata(&resolved).map_err(describe)?.is_file() {
        return Err("it is not a regular file".into());
    }
    let mut bytes = Vec::new();
    File::open(resolved)
        .and_then(|file| file.take(MAX_MANIFEST_BYTES + 1).read_to_end(&mut bytes))
        .map_err(describe)?;
    if bytes.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(format!("it is larger than {MAX_MANIFEST_BYTES} bytes"));
    }
    Ok((project, bytes))
}

type Item<'t, 'i> = &'t Spanned<DeValue<'i>>;

/// A table with its name, such as `datasets.pings`, for messages.
struct Section<'t, 'i> {
    name: String,
    /// The key that names the table. The document itself has none.
    span: Option<Range<usize>>,
    table: &'t DeTable<'i>,
}

impl<'t, 'i> Section<'t, 'i> {
    fn path_of(&self, key: &str) -> String {
        if self.name.is_empty() {
            shown(key)
        } else {
            format!("{}.{}", self.name, shown(key))
        }
    }

    /// The entries in the order of the file.
    fn entries(&self) -> Vec<(&'t str, Range<usize>, Item<'t, 'i>)> {
        let mut entries: Vec<_> = self
            .table
            .iter()
            .map(|(key, item)| (key.get_ref().as_ref(), key.span(), item))
            .collect();
        entries.sort_by_key(|(_, span, _)| span.start);
        entries
    }
}

/// Text from the manifest with control characters escaped, so that a message
/// cannot drive a terminal.
fn shown(text: &str) -> String {
    text.escape_debug().to_string()
}

/// Each method that returns an `Option` has reported why when it gives `None`.
struct Loader<'a> {
    file: &'a str,
    project: PathBuf,
    diagnostics: Vec<Diagnostic>,
}

impl Loader<'_> {
    fn error(
        &mut self,
        code: Code,
        span: Option<Range<usize>>,
        message: String,
        expected: Option<Value>,
        actual: Option<Value>,
    ) {
        self.diagnostics.push(Diagnostic {
            span: span.map(|span| Location {
                file: self.file.to_owned(),
                span: Span::new(span.start, span.end),
            }),
            expected,
            actual,
            ..Diagnostic::error(code, message)
        });
    }

    fn document(&mut self, bytes: &[u8]) -> Option<Manifest> {
        let source = match std::str::from_utf8(bytes) {
            Ok(source) => source,
            Err(error) => {
                let start = error.valid_up_to();
                let message = "The manifest is not valid UTF-8.".to_owned();
                let span = Some(start..start + 1);
                self.error(Code::ManifestSyntax, span, message, None, None);
                return None;
            }
        };
        let root = match DeTable::parse(source) {
            Ok(root) => root,
            Err(error) => {
                let span = error
                    .span()
                    .filter(|span| source.get(span.clone()).is_some());
                let message = format!("The manifest is not valid TOML: {}.", error.message());
                self.error(Code::ManifestSyntax, span, message, None, None);
                return None;
            }
        };
        let root = Section {
            name: String::new(),
            span: None,
            table: root.get_ref(),
        };
        self.reject_unknown_keys(&root, &["project", "datasets", "policy"]);

        let project_name = self
            .required_section(&root, "project")
            .and_then(|section| self.project(&section));
        let policy = self
            .required_section(&root, "policy")
            .and_then(|section| self.policy(&section));
        let read_roots: Option<BTreeSet<PathBuf>> = policy
            .as_ref()
            .map(|policy| policy.terms().read_roots.iter().cloned().collect());

        let mut datasets = Vec::new();
        if let Some((key, item)) = root.table.get_key_value("datasets") {
            if let Some(section) = self.section(&root, "datasets", key.span(), item) {
                for (name, span, item) in section.entries() {
                    self.identifier("dataset", name, span.clone());
                    if let Some(section) = self.section(&section, name, span, item) {
                        datasets.extend(self.dataset(name, &section, read_roots.as_ref()));
                    }
                }
            }
        }
        Some(Manifest {
            project_name: project_name?,
            datasets,
            policy: policy?,
        })
    }

    fn project(&mut self, section: &Section) -> Option<String> {
        self.reject_unknown_keys(section, &["name", "language"]);
        let name = self.required_string(section, "name");
        if let Some((name, span)) = &name {
            let valid = name.starts_with(|c: char| c.is_ascii_alphabetic())
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
            if !valid {
                self.error(
                    Code::ManifestInvalidName,
                    Some(span.clone()),
                    format!("`{}` is not a valid project name.", shown(name)),
                    Some(json!({"pattern": "^[A-Za-z][A-Za-z0-9_-]*$"})),
                    Some(json!({"value": name})),
                );
            }
        }
        self.required_choice(section, "language", &[(LANGUAGE_VERSION, ())]);
        name.map(|(name, _)| name.to_owned())
    }

    fn policy(&mut self, section: &Section) -> Option<RequestedPolicy> {
        self.reject_unknown_keys(
            section,
            &[
                "read_roots",
                "write_roots",
                "network",
                "max_input_bytes",
                "max_output_rows",
                "timeout_ms",
            ],
        );
        // Every key is read before any `?`, so that all errors are reported.
        let read_roots = self.required_roots(section, "read_roots");
        let write_roots = self.required_roots(section, "write_roots");
        let network = self.required(section, "network").and_then(|item| {
            let network = item.get_ref().as_bool();
            if network.is_none() {
                self.wrong_type(&section.path_of("network"), "boolean", item);
            }
            network
        });
        let max_input_bytes = self.required_limit(section, "max_input_bytes");
        let max_output_rows = self.required_limit(section, "max_output_rows");
        let timeout_ms = self.required_limit(section, "timeout_ms");
        let (read_roots, declared_read) = read_roots?;
        let (write_roots, declared_write) = write_roots?;
        let terms = PolicyTerms {
            read_roots,
            write_roots,
            network: network?,
            max_input_bytes: max_input_bytes?,
            max_output_rows: max_output_rows?,
            timeout_ms: timeout_ms?,
        };
        Some(RequestedPolicy::new(terms, declared_read, declared_write))
    }

    /// `read_roots` is `None` when the policy has errors of its own. The path
    /// is then checked against the project alone.
    fn dataset(
        &mut self,
        name: &str,
        section: &Section,
        read_roots: Option<&BTreeSet<PathBuf>>,
    ) -> Option<Dataset> {
        self.reject_unknown_keys(section, &["path", "format", "schema"]);
        let path = self
            .required_string(section, "path")
            .and_then(|(declared, span)| {
                let path = self.path(&section.path_of("path"), declared, span.clone())?;
                // A set lookup for each ancestor, so many roots stay cheap.
                if read_roots.is_some_and(|roots| !path.ancestors().any(|a| roots.contains(a))) {
                    let name = section.path_of("path");
                    self.path_error(&name, declared, span, PathProblem::OutsideReadRoots);
                    return None;
                }
                Some((path, self.project.join(declared)))
            });
        let format = self.required_choice(
            section,
            "format",
            &[("csv", Format::Csv), ("parquet", Format::Parquet)],
        );
        let mut schema = Vec::new();
        if let Some(section) = self.required_section(section, "schema") {
            if section.table.is_empty() {
                self.error(
                    Code::ManifestUnsupportedValue,
                    section.span,
                    format!("`{}` must declare at least one field.", section.name),
                    Some(json!({"min_fields": 1})),
                    Some(json!({"fields": 0})),
                );
                return None;
            }
            for (name, span, item) in section.entries() {
                self.identifier("field", name, span);
                schema.extend(self.field(name, &section, item, format));
            }
        }
        let (path, declared_path) = path?;
        Some(Dataset {
            name: name.to_owned(),
            path,
            declared_path,
            format: format?,
            schema,
        })
    }

    fn field(
        &mut self,
        name: &str,
        section: &Section,
        item: Item,
        format: Option<Format>,
    ) -> Option<Field> {
        use ScalarType::{Bool, Float64, Int64, String};
        let mut choices = vec![
            ("Bool", (Bool, false)),
            ("Bool?", (Bool, true)),
            ("Int64", (Int64, false)),
            ("Int64?", (Int64, true)),
            ("Float64", (Float64, false)),
            ("Float64?", (Float64, true)),
            ("String", (String, false)),
            ("String?", (String, true)),
        ];
        if format == Some(Format::Parquet) {
            choices.extend([
                ("Point<OGC:CRS84>", (ScalarType::Point, false)),
                ("Point<EPSG:3857>", (ScalarType::WebMercator, false)),
            ]);
        }
        let (scalar, nullable) = self.choice(&section.path_of(name), item, &choices)?;
        Some(Field {
            name: name.to_owned(),
            scalar,
            nullable,
        })
    }

    /// Reports a name that no GeoX program could refer to. The lexer decides,
    /// so this rule cannot drift from the grammar.
    fn identifier(&mut self, what: &str, name: &str, span: Range<usize>) {
        let whole = Span::new(0, name.len());
        let valid = lex(name, "")
            .tokens
            .first()
            .is_some_and(|token| token.kind == TokenKind::Ident && token.span == whole);
        if !valid {
            self.error(
                Code::ManifestInvalidName,
                Some(span),
                format!("`{}` is not a valid {what} name.", shown(name)),
                Some(json!({"token": "IDENT"})),
                Some(json!({"value": name})),
            );
        }
    }

    fn reject_unknown_keys(&mut self, section: &Section, known: &[&str]) {
        for (key, span, _) in section.entries() {
            if !known.contains(&key) {
                self.error(
                    Code::ManifestUnknownKey,
                    Some(span),
                    format!("Unknown key `{}`.", section.path_of(key)),
                    Some(json!({"one_of": known})),
                    Some(json!({"key": key})),
                );
            }
        }
    }

    fn required<'t, 'i>(&mut self, section: &Section<'t, 'i>, key: &str) -> Option<Item<'t, 'i>> {
        let item = section.table.get(key);
        if item.is_none() {
            self.error(
                Code::ManifestMissingKey,
                section.span.clone(),
                format!("The key `{}` is missing.", section.path_of(key)),
                Some(json!({"key": key})),
                None,
            );
        }
        item
    }

    fn required_section<'t, 'i>(
        &mut self,
        parent: &Section<'t, 'i>,
        key: &str,
    ) -> Option<Section<'t, 'i>> {
        let item = self.required(parent, key)?;
        let (found, _) = parent.table.get_key_value(key)?;
        self.section(parent, key, found.span(), item)
    }

    fn section<'t, 'i>(
        &mut self,
        parent: &Section<'t, 'i>,
        key: &str,
        span: Range<usize>,
        item: Item<'t, 'i>,
    ) -> Option<Section<'t, 'i>> {
        let name = parent.path_of(key);
        let Some(table) = item.get_ref().as_table() else {
            self.wrong_type(&name, "table", item);
            return None;
        };
        Some(Section {
            name,
            span: Some(span),
            table,
        })
    }

    fn wrong_type(&mut self, name: &str, expected: &str, item: Item) {
        let actual = item.get_ref().type_str();
        self.error(
            Code::ManifestWrongType,
            Some(item.span()),
            format!("`{name}` must have the TOML type {expected} and not {actual}."),
            Some(json!({"type": expected})),
            Some(json!({"type": actual})),
        );
    }

    fn string<'t>(&mut self, name: &str, item: Item<'t, '_>) -> Option<(&'t str, Range<usize>)> {
        let Some(text) = item.get_ref().as_str() else {
            self.wrong_type(name, "string", item);
            return None;
        };
        Some((text, item.span()))
    }

    fn required_string<'t>(
        &mut self,
        section: &Section<'t, '_>,
        key: &str,
    ) -> Option<(&'t str, Range<usize>)> {
        let item = self.required(section, key)?;
        self.string(&section.path_of(key), item)
    }

    fn choice<T: Copy>(&mut self, name: &str, item: Item, choices: &[(&str, T)]) -> Option<T> {
        let (text, span) = self.string(name, item)?;
        let found = choices.iter().find(|(choice, _)| *choice == text);
        if found.is_none() {
            let accepted: Vec<&str> = choices.iter().map(|(choice, _)| *choice).collect();
            self.error(
                Code::ManifestUnsupportedValue,
                Some(span),
                format!("`{name}` does not support the value `{}`.", shown(text)),
                Some(json!({"one_of": accepted})),
                Some(json!({"value": text})),
            );
        }
        found.map(|(_, value)| *value)
    }

    fn required_choice<T: Copy>(
        &mut self,
        section: &Section,
        key: &str,
        choices: &[(&str, T)],
    ) -> Option<T> {
        let item = self.required(section, key)?;
        self.choice(&section.path_of(key), item, choices)
    }

    /// A limit in `[1, i64::MAX]`, the positive range of a TOML integer.
    fn required_limit(&mut self, section: &Section, key: &str) -> Option<u64> {
        let item = self.required(section, key)?;
        let name = section.path_of(key);
        let Some(integer) = item.get_ref().as_integer() else {
            self.wrong_type(&name, "integer", item);
            return None;
        };
        let value = i64::from_str_radix(integer.as_str(), integer.radix()).ok();
        let limit = value.and_then(|v| u64::try_from(v).ok()).filter(|&v| v > 0);
        if limit.is_none() {
            self.error(
                Code::ManifestOutOfRange,
                Some(item.span()),
                format!("`{name}` is outside its range."),
                Some(json!({"type": "integer", "min": 1, "max": i64::MAX})),
                value.map(|value| json!({"value": value})),
            );
        }
        limit
    }

    fn required_roots(
        &mut self,
        section: &Section,
        key: &str,
    ) -> Option<(Vec<PathBuf>, Vec<PathBuf>)> {
        let item = self.required(section, key)?;
        let name = section.path_of(key);
        let Some(array) = item.get_ref().as_array() else {
            self.wrong_type(&name, "array", item);
            return None;
        };
        let roots: Vec<_> = array
            .iter()
            .map(|item| {
                let (declared, span) = self.string(&name, item)?;
                Some((
                    self.path(&name, declared, span)?,
                    self.project.join(declared),
                ))
            })
            .collect();
        roots.into_iter().collect()
    }

    fn path(&mut self, name: &str, declared: &str, span: Range<usize>) -> Option<PathBuf> {
        resolve_in_project(&self.project, declared)
            .map_err(|problem| self.path_error(name, declared, span, problem))
            .ok()
    }

    /// Names the declared path only. Where a link leads is not reported,
    /// because that would describe files outside the project.
    fn path_error(&mut self, name: &str, path: &str, span: Range<usize>, problem: PathProblem) {
        let (problem, description) = problem.describe();
        self.error(
            Code::ManifestPath,
            Some(span),
            format!("The path `{}` in `{name}` {description}.", shown(path)),
            None,
            Some(json!({"path": path, "problem": problem})),
        );
    }
}
