//! Why a job failed.

use geox::job::{Failure, H3_POLAR_MARK, SCHEMA_MARK, WEB_MERCATOR_MARK};

pub type Outcome<T> = Result<T, Fault>;

#[derive(Debug)]
pub struct Fault {
    pub failure: Failure,
    pub message: String,
}

/// Prefix for errors raised by the worker's coordinate functions.
pub const WKB_POLYGON_MARK: &str = "geox-wkb-polygon: ";
pub const AREA_MARK: &str = "geox-area: ";
pub const WKB_POINT_MARK: &str = "geox-wkb-point: ";
pub const COORDINATE_MARK: &str = "geox-coordinate: ";

/// DuckDB can quote input lines of up to 2 MB in an error.
const MAX_MESSAGE_CHARS: usize = 2000;

impl Fault {
    /// Control characters are escaped, because a message can quote the input
    /// and may end up on a terminal.
    pub fn new(failure: Failure, message: impl AsRef<str>) -> Self {
        let mut chars = message.as_ref().chars();
        let mut clean = String::new();
        for char in chars.by_ref().take(MAX_MESSAGE_CHARS) {
            if char.is_control() && char != '\n' {
                clean.extend(char.escape_default());
            } else {
                clean.push(char);
            }
        }
        if chars.next().is_some() {
            clean.push_str("...");
        }
        Fault {
            failure,
            message: clean,
        }
    }

    pub fn engine(message: impl AsRef<str>) -> Self {
        Fault::new(Failure::Engine, message)
    }

    pub fn schema(message: impl AsRef<str>) -> Self {
        Fault::new(Failure::Schema, message)
    }

    /// Classifies an error text of DuckDB. A mark counts only right after the
    /// error type, where text quoted from the input cannot stand.
    pub fn from_duckdb(text: &str) -> Self {
        let raised = text.strip_prefix("Invalid Input Error: ").unwrap_or(text);
        if let Some(message) = raised.strip_prefix(COORDINATE_MARK) {
            Fault::new(Failure::Coordinate, message)
        } else if let Some(message) = raised.strip_prefix(WKB_POINT_MARK) {
            Fault::new(Failure::WkbPoint, message)
        } else if let Some(message) = raised.strip_prefix(WKB_POLYGON_MARK) {
            Fault::new(Failure::WkbPolygon, message)
        } else if raised == WEB_MERCATOR_MARK {
            Fault::new(Failure::Projection, WEB_MERCATOR_MARK)
        } else if let Some(message) = raised.strip_prefix(AREA_MARK) {
            Fault::new(Failure::Area, message)
        } else if raised == H3_POLAR_MARK {
            Fault::new(Failure::H3Polar, H3_POLAR_MARK)
        } else if let Some(message) = raised.strip_prefix(SCHEMA_MARK) {
            Fault::new(Failure::Schema, message)
        } else if text.starts_with("Out of Memory Error") {
            Fault::new(Failure::Memory, text.lines().next().unwrap_or(text))
        } else {
            // What follows is advice on DuckDB options, which a user cannot set.
            let end = text.find("\nPossible").unwrap_or(text.len());
            Fault::engine(text[..end].trim_end())
        }
    }
}
