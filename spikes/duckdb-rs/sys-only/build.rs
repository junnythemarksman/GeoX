//! Points the linker at a prebuilt libduckdb outside the repository.
//!
//! `GEOX_DUCKDB_LIB_DIR` is used instead of `DUCKDB_LIB_DIR` because
//! `libduckdb-sys` copies the library into `target/` when the latter is set.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=GEOX_DUCKDB_LIB_DIR");
    let Ok(dir) = std::env::var("GEOX_DUCKDB_LIB_DIR") else {
        println!(
            "cargo:warning=GEOX_DUCKDB_LIB_DIR is not set, so the linker searches system paths"
        );
        return;
    };
    println!("cargo:rustc-link-search=native={dir}");
    println!("cargo:rustc-link-arg=-Wl,-rpath,{dir}");
}
