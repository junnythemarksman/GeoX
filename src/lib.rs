//! The GeoX compiler library. It holds the diagnostic protocol, the
//! project manifest, the registry of builtins, the syntax, the semantic checks
//! and the logical IR.

pub mod diagnostics;
pub mod ir;
pub mod job;
pub mod manifest;
pub mod registry;
pub mod semantics;
pub mod sql;
pub mod syntax;
