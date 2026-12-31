//! The GeoX compiler library. It holds the diagnostic protocol, the
//! project manifest, the registry of builtins, the syntax and the semantic
//! checks.

pub mod diagnostics;
pub mod manifest;
pub mod registry;
pub mod semantics;
pub mod syntax;
