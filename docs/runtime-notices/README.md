# Rust runtime and DuckDB data notices

These are upstream notices for the reviewed Linux x86-64 components.
[SHA256SUMS](SHA256SUMS) records the original bytes of each upstream file.
The installer copies those files and this guide under `share/geox/docs/runtime-notices`.
To check them offline, run `sha256sum --check --strict SHA256SUMS` in that
directory. See the [notice index](../../THIRD_PARTY_NOTICES.md) for other
components and the scope of this evidence.

## Rust 1.95.0

The Rust Project Contributors' [copyright](rust-1.95.0-COPYRIGHT),
[MIT](rust-1.95.0-LICENSE-MIT) and [Apache](rust-1.95.0-LICENSE-APACHE)
texts come from [Rust revision 59807616](https://github.com/rust-lang/rust/tree/59807616e1fa2540724bfbac14d7976d7e4a3860).
The [standard-library copyright report](rust-1.95.0-COPYRIGHT-library.html)
is the unmodified `share/doc/rust/COPYRIGHT-library.html` from the
`1.95.0-x86_64-unknown-linux-gnu` toolchain.

Both inspected executables contain source paths for the five crates below.
The standard-library report omits addr2line and miniz_oxide. This directory
includes every packaged license file from all five archives. Archive SHA-256
values matched the [Rust library lockfile](https://github.com/rust-lang/rust/blob/59807616e1fa2540724bfbac14d7976d7e4a3860/library/Cargo.lock)
with SHA-256 `24ee3436f747470180e01a14bb9dea54eba96be15f65ab0407922a7132de84b4`.
Each filename joins the versioned archive directory and license filename
with a hyphen. These inputs supplement GeoX's own Cargo inventory.

| Archive | Packaged files | Archive SHA-256 |
| --- | --- | --- |
| [addr2line 0.25.1](https://static.crates.io/crates/addr2line/addr2line-0.25.1.crate) | MIT, Apache | `1b5d307320b3181d6d7954e663bd7c774a838b8220fe0593c86d9fb09f498b4b` |
| [gimli 0.32.3](https://static.crates.io/crates/gimli/gimli-0.32.3.crate) | MIT, Apache | `e629b9b98ef3dd8afe6ca2bd0f89306cec16d43d907889945bc5d6687f2f13c7` |
| [hashbrown 0.16.1](https://static.crates.io/crates/hashbrown/hashbrown-0.16.1.crate) | MIT, Apache | `841d1cc9bed7f9236f321df977030373f4a4163ae1a7dbfe1a51a2c1a51d9100` |
| [miniz_oxide 0.8.9](https://static.crates.io/crates/miniz_oxide/miniz_oxide-0.8.9.crate) | LICENSE, MIT, Apache, Zlib | `1fa76a2c86f704bdb222d66965fb3d63269ce38518b83cb0575fca855ebb6316` |
| [rustc-demangle 0.1.27](https://static.crates.io/crates/rustc-demangle/rustc-demangle-0.1.27.crate) | MIT, Apache | `b50b8869d9fc858ce7266cce0194bd74df58b9d0e3f6df3a9fc8eb470d95c09d` |

## DuckDB 2.0.1 embedded data

DuckDB's [collation generator](https://github.com/duckdb/duckdb/blob/8d78114e90a53823803660bf821f6073ac87da8c/extension/icu/scripts/generate_collation_data.py)
and [generated source header](https://github.com/duckdb/duckdb/blob/8d78114e90a53823803660bf821f6073ac87da8c/extension/icu/collation/generated/collation_data.cpp)
identify CLDR 48 and Unicode Character Database 17.0.0.

- The [CLDR license](cldr-48-LICENSE) matched both the release-48 tag and
  [revision acd6d88a](https://github.com/unicode-org/cldr/blob/acd6d88ae493633240e19a87a721076a8a75c310/LICENSE).
- The [UCD 17 readme](ucd-17.0.0-ReadMe.txt) is from the
  [versioned release](https://www.unicode.org/Public/17.0.0/ucd/ReadMe.txt).
  It directs readers to the [Unicode terms](https://www.unicode.org/copyright.html).
  The [Unicode License v3](unicode-2027-01-02-LICENSE) is the 2027-01-02
  snapshot of the [license those terms reference](https://www.unicode.org/license.txt).
  The URL is unversioned. The original release-date text was not verified.

DuckDB's [time-zone generator](https://github.com/duckdb/duckdb/blob/8d78114e90a53823803660bf821f6073ac87da8c/extension/icu/scripts/generate_tz_data.py)
uses ICU data files. The [generated source header](https://github.com/duckdb/duckdb/blob/8d78114e90a53823803660bf821f6073ac87da8c/extension/icu/datetime/generated/tz_data.cpp)
identifies IANA release 2026f. The [ICU data license](icu-data-2026f-LICENSE)
comes from the [2026f update](https://github.com/unicode-org/icu-data/blob/6eac2f4d349d9f4a0825103bb41845d8e5ab7add/LICENSE).
Both [source files](https://github.com/unicode-org/icu-data/tree/6eac2f4d349d9f4a0825103bb41845d8e5ab7add/tzdata/icunew/2026f/44)
credit Unicode, Inc. and others from 2016 onward. Their SHA-256 values at
that revision were:

- `zoneinfo64.txt` — `c00113c3f361d7ba26139e89742ed4e2d2de43cbbfeb6360abea072a60134cbc`
- `windowsZones.txt` — `93137a1099f724733eb279c4806e43eebcdbbbae1c702c66067b6fd925ee89a2`

The [IANA license](tzdata2026f-LICENSE) is from
[tzdata2026f.tar.gz](https://data.iana.org/time-zones/releases/tzdata2026f.tar.gz),
SHA-256 `01b4a91cec5167ed48c11e8ab78f2048cead78ce94b0cafcad0ae8c5a3044d3d`.
These references identify matching upstream releases. The generator reads
moving URLs, and the exact files consumed by the upstream binary build
have not been independently attested.
