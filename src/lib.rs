//! The GeoX compiler library. It holds the diagnostic protocol, the
//! project manifest, the registry of builtins, the syntax, the semantic checks,
//! the logical IR and the parent side of `geox run`.

pub mod diagnostics;
pub mod digest;
pub mod incremental;
pub mod ir;
pub mod job;
pub mod manifest;
pub mod publish;
pub mod registry;
pub mod run;
pub mod semantics;
pub mod spatial;
pub mod sql;
pub mod syntax;
