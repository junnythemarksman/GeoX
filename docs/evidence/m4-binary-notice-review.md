# Linux redistribution review, 2027-01-02

This is a component check of available Linux x86-64 evaluation builds.
The final installation needs its own inventory and distribution decision.
No binary redistribution approval is recorded here.

| Inspected ELF file | SHA-256 |
| --- | --- |
| GeoX CLI | `bcb3b5af259c665acb7ca1cf53628ec1b7ed80e228401dd8b686497ebcdc55b6` |
| GeoX worker | `a45c1b5a62d3fd2e1debf4473120c8fe679efd63a784facc6bcc3b98737f7988` |
| DuckDB 2.0.1 shared library | `8c21ed8e6016bda56658332f00cc3c36c9fe37950a18ce5fd25d963d848e2b8b` |

## Findings

- **Rust runtime.** Both executables contain paths for addr2line 0.25.1,
  gimli 0.32.3, hashbrown 0.16.1, miniz_oxide 0.8.9 and rustc-demangle
  0.1.27. The [Cargo appendix](LICENSES-cargo.md) targets the project
  graph and omits these exact versions. Rust 1.95.0's local
  `share/doc/rust/COPYRIGHT-library.html` lists only gimli, hashbrown and
  rustc-demangle of those five. It is referenced but absent from the
  installation. Include reviewed runtime notices and account for the two
  omissions using the [matching archives](../m4-rights-review.md#rust-and-native-code).
  Source paths provide a lower bound on coverage.
- **H3 and Thrift.** The worker exposes `h3o::` and `h3o_bit::` symbols.
  The [supplement](third-party-notice-draft.md) preserves both projects'
  common BSD text and identifies the listed author. Neither package supplies
  the referenced copyright line in its license. A scan of their Rust,
  Markdown, text and TOML files found no copyright line to add. Seek the
  intended attribution without inventing an owner or date. The CLI has
  `polars_parquet_format::thrift::` symbols and DuckDB has
  `duckdb_apache::thrift::` symbols. The candidate Apache notices are
  included. The pinned generator versions do not prove either runtime's
  lineage. The Rust crate's only packaged license file is for varint.
- **DuckDB.** The unstripped library contains symbols for Brotli, LZ4,
  Snappy, Zstandard, RE2, jemalloc, mbed TLS, utf8proc and t-digest.
  The [native appendix](LICENSES-native.md) includes their packaged
  notices. Symbols `duckdb::collation::collation_dictionary` and
  `duckdb::datetime::TZ_COMPRESSED` confirm embedded tables. Reconcile the
  [CLDR 48, UCD 17 and IANA 2026f inputs](../m4-rights-review.md#rust-and-native-code)
  with their specific terms. The utf8proc and unicode-ident credits do
  not identify those inputs. A symbol match alone cannot establish every
  source file or required attribution.
- **GEOS.** Neither GeoX executable has a GEOS `DT_NEEDED` entry. The
  [worker](../../worker/src/functions/spatial.rs) loads the system C
  library on demand. The [sandbox](../../src/run/sandbox/linux.rs)
  permits [specific C and core paths](../../src/spatial.rs). The C library
  directly needs `libgeos.so.3.12.1`. GeoX checks the version string
  `3.12.1-CAPI-1.18.1` exactly, without pinning the library bytes. A
  compatible rebuild reporting a different version will be refused.
  Package notices and LGPL 2.1 are included, and neither GEOS library
  ships in the prefix. Verify an interface-compatible modified build and
  review the applicable [LGPL 2.1 section 6](https://www.gnu.org/licenses/old-licenses/lgpl-2.1.en.html)
  distribution option before relying on dynamic replacement.

## Repeat against the intended prefix

Use the unstripped build corresponding to the proposed artifacts. Review
the build records alongside the symbol output. Stripping and optimization
can remove names.

```sh
for file in "$prefix"/libexec/geox/geox "$prefix"/libexec/geox/geox-worker "$prefix"/lib/libduckdb.so; do
    sha256sum "$file"
    readelf -d "$file" | grep NEEDED
    strings "$file" | grep -Eo '/rust/deps/[^/ ]+/src/' | sort -u
    nm -C "$file" | grep -Ei 'h3o(_bit)?::|thrift::|collation_dictionary|TZ_COMPRESSED|brotli|lz4|snappy|zstd|re2::|jemalloc|mbedtls|utf8proc|tdigest'
done
readelf -d /lib/x86_64-linux-gnu/libgeos_c.so.1.18.1 | grep NEEDED
```
