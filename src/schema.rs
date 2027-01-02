//! `geox schema` reports only the selected dataset's declaration.

use std::path::Path;

use geox::diagnostics::{Code, Diagnostic};
use geox::job::ColumnType;
use geox::manifest::{self, Format};
use geox::semantics::ValueType;
use serde_json::json;

use crate::cli::Success;

pub fn run(name: &str) -> Result<Success, Vec<Diagnostic>> {
    let manifest = manifest::load(Path::new("geox.toml"))
        .map_err(|errors| errors.into_iter().map(redact).collect::<Vec<_>>())?;
    let dataset = manifest.dataset(name).ok_or_else(|| {
        vec![Diagnostic::error(
            Code::BindUnknownDataset,
            "The manifest declares no dataset with that name.",
        )]
    })?;
    let format = match dataset.format {
        Format::Csv => "csv",
        Format::Parquet => "parquet",
    };
    let mut text = format!("Declared schema for `{name}` ({format})");
    let mut fields = Vec::new();
    for field in &dataset.schema {
        let ty = ValueType {
            ty: field.scalar.into(),
            nullable: field.nullable,
        };
        let crs = ColumnType::from_type(ty.ty)
            .and_then(ColumnType::geometry)
            .map(|geometry| geometry.crs);
        text.push_str(&format!("\n  {}: {ty}", field.name));
        fields.push(json!({
            "name": field.name,
            "type": ty.ty.to_string(),
            "nullable": ty.nullable,
            "crs": crs,
        }));
    }
    Ok(Success {
        text,
        fields: vec![(
            "schema",
            json!({
                "schema_version": 1,
                "source": "manifest",
                "dataset": dataset.name,
                "format": dataset.format,
                "fields": fields,
            }),
        )],
    })
}

/// Loader messages, hints and structured details can quote paths, invalid TOML
/// or other datasets. Preserve only the code and location in the fixed file.
fn redact(error: Diagnostic) -> Diagnostic {
    let message = match error.code {
        Code::ManifestUnreadable => "GeoX could not read the project manifest.",
        Code::ManifestSyntax => "The manifest must be valid UTF-8 TOML.",
        Code::ManifestUnknownKey => "The manifest contains an unknown key.",
        Code::ManifestMissingKey => "The manifest lacks a required key.",
        Code::ManifestWrongType => "A manifest value has the wrong TOML type.",
        Code::ManifestUnsupportedValue => "The manifest contains an unsupported declaration.",
        Code::ManifestOutOfRange => "A policy limit is out of range.",
        Code::ManifestInvalidName => "The manifest contains an invalid name.",
        Code::ManifestPath => "A manifest path is malformed or disallowed.",
        _ => "The project manifest is invalid.",
    };
    Diagnostic {
        span: error.span,
        ..Diagnostic::error(error.code, message)
    }
}
