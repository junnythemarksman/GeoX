//! Points the linker at a prebuilt libduckdb outside the repository.
//!
//! `GEOX_DUCKDB_LIB_DIR` is used instead of `DUCKDB_LIB_DIR` because
//! `libduckdb-sys` copies the library into `target/` when the latter is set.

use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=GEOX_DUCKDB_LIB_DIR");
    let Ok(dir) = std::env::var("GEOX_DUCKDB_LIB_DIR") else {
        println!(
            "cargo:warning=GEOX_DUCKDB_LIB_DIR is not set, so the linker searches the system \
             paths. Run scripts/setup-duckdb.sh to install DuckDB"
        );
        return;
    };
    let path = Path::new(&dir);
    assert!(
        path.is_absolute() && path.join("libduckdb.so").is_file(),
        "GEOX_DUCKDB_LIB_DIR must be an absolute path to a folder that holds libduckdb.so, \
         which scripts/setup-duckdb.sh installs"
    );
    println!("cargo:rustc-link-search=native={dir}");
    // Separate arguments keep a path with a comma intact, unlike -Wl.
    for argument in ["-Xlinker", "-rpath", "-Xlinker", &dir] {
        println!("cargo:rustc-link-arg={argument}");
    }
}
