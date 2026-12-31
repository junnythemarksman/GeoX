//! Runs the first-run fixtures through DuckDB from Rust and reports what works.

mod cells;
mod fixtures;
mod h3_compare;
mod security;

use std::error::Error;
use std::path::{Path, PathBuf};

use duckdb::{Config, Connection};

pub type Outcome<T> = Result<T, Box<dyn Error>>;

pub const ENGINE: &str = "v2.0.1";

fn main() -> Outcome<()> {
    let mut args = std::env::args_os().skip(1);
    let usage =
        "usage: geox-duckdb-probe <fixtures|security|compare|install-h3> EXTENSION_DIR FIXTURE_DIR";
    let command = args.next().ok_or(usage)?;
    let extensions = PathBuf::from(args.next().ok_or(usage)?);
    let fixtures = PathBuf::from(args.next().ok_or(usage)?).canonicalize()?;
    match command.to_str() {
        Some("fixtures") => fixtures::run(&extensions, &fixtures),
        Some("security") => security::run(&extensions, &fixtures),
        Some("compare") => h3_compare::run(&extensions, &fixtures),
        // The only command that uses the network. It downloads third-party code.
        Some("install-h3") => {
            Ok(open(&extensions, true)?.execute_batch("INSTALL h3 FROM community")?)
        }
        _ => Err(usage.into()),
    }
}

/// Opens an in-memory engine that never installs or loads anything by itself.
pub fn open(extensions: &Path, community: bool) -> Outcome<Connection> {
    let extensions = extensions.to_str().ok_or("extension path is not UTF-8")?;
    let config = Config::default()
        .with("extension_directory", extensions)?
        .with("autoinstall_known_extensions", "false")?
        .with("autoload_known_extensions", "false")?
        .with("allow_community_extensions", community.to_string())?
        .with("allow_extension_repositories", "forbidden")?
        .with("allow_persistent_secrets", "false")?
        .with("temp_directory", "")?
        .with("memory_limit", "1GB")?
        .with("threads", "4")?;
    let db = Connection::open_in_memory_with_flags(config)?;
    let version: String = db.query_row("SELECT version()", [], |row| row.get(0))?;
    expect("DuckDB version", version.as_str(), ENGINE)?;
    Ok(db)
}

pub fn expect<T: PartialEq + std::fmt::Debug>(label: &str, actual: T, expected: T) -> Outcome<()> {
    if actual == expected {
        return Ok(());
    }
    Err(format!("{label}: expected {expected:?}, got {actual:?}").into())
}
