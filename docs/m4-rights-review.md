# M4 release rights and history review

**Publication remains blocked.** The initial history check on 2027-01-01
covered 34 commits through `c45a760c1c6c2d561ec5fe164dfe8bc95587349a`.
The follow-up below covers 39 commits through `0c1b48f` and the working
tree's dependencies and data. The tree contains uncommitted changes.
There is no immutable preview candidate or clearance decision.

The owner selected Apache-2.0 for GeoX. The root [LICENSE](../LICENSE)
and package metadata record that decision. Review third-party materials
separately for each proposed distribution.

## Decisions still needed

| Owner | Evidence and action before publication |
| --- | --- |
| Project owner and counsel | The owner selected Apache-2.0; both [CLI](../Cargo.toml) and [worker](../worker/Cargo.toml) record it and still disable publishing. One distinct author email and zero `Signed-off-by` trailers in the earlier local history establish no chain of title. Confirm authorship, employer and contributor permissions, imports and generated material across code, specs, docs, skills and examples. Review notices and contribution terms. |
| Naming owner | The [roadmap](../GeoX_ROADMAP.md) flags an independent identity at `geox.dev`; the limited search below found additional overlapping uses. Check relevant jurisdictions, domains, GitHub organization and repository, target registries including crates.io, both executable names and the `.geox` association. Record dated results and control of the chosen namespaces. Resolve conflicts and document any migration before tagging. |
| Data owner | Trace [first-run](../fixtures/first-run/README.md) CSV and Parquet files, [UTC](../fixtures/mobility-utc/README.md) events, [spatial vectors](../fixtures/spatial-alpha/README.md) including H3 C reference output, benchmark results and evaluation samples to generators or permitted sources. Confirm redistribution and attribution per asset. Keep private trials, seeds, raw captures and identifying machine details out of public artifacts. |
| Data and release owners | The [vector contract](../spec/vector.md) traces the two [embedded CRS definitions](../worker/src/input/crs/) to PROJ 9.4.0. Review the underlying EPSG and OGC data terms, attribution and permitted reuse in source, executables and emitted GeoParquet metadata. |

## Later name and public-head checks

On 2027-01-01, a limited web review found that [GeoX Hungary](https://geox.hu/en/about-us/)
describes mapping, GIS and mobility services under the same name, and another
[GeoX API](https://api.geox.ai/) describes geospatial data services. PyPI also
lists an existing [`geox` project](https://pypi.org/project/geox/). These are
potential confusion and namespace conflicts for the naming owner to assess;
they are not a legal determination. The crates.io page did not expose enough
information to establish availability. No trademark register, full domain
search, executable-name ownership or jurisdiction-specific clearance was
completed. Do not infer that any name or namespace is available from this
short search.

On the same date, `git ls-remote --heads --tags origin` returned one
advertised branch, `main`, at `0c1b48f4fa4d3d5a266d52ae28210b6a1671b44d`, and no tags.
All local refs pointed to that commit in a non-shallow checkout. Gitleaks
8.21.2 scanned 39 local commits with the command below and reported no
findings. This evidence covers those observed heads and history only, not
unfetched hidden refs, unreachable objects, subsequent commits or release
artifacts. It does not replace manual review or prove the absence of secrets.

## Example data and figures

On 2027-01-01 the seven bundled input files matched the SHA-256 values in
the example guides or [join verifier](../examples/join-real/verify.py).
The [example](../scripts/plot-real-examples.py) and
[comparison](../benchmarks/plot_comparison.py) scripts reproduced all seven
checked-in PNGs byte for byte with Matplotlib 3.6.3. This checks the local
snapshots and plots. It does not verify the original downloads.

| Assets | Source and attribution recorded in the guides and figures |
| --- | --- |
| [Earthquake CSV and daily chart](../examples/usgs-earthquakes/README.md#data-and-provenance) | U.S. Geological Survey, ANSS ComCat, US catalog. The [USGS policy](https://www.usgs.gov/information-policies-and-instructions/copyrights-and-credits) distinguishes USGS data from third-party material. |
| [Weather JSON, CSV and heatmap](../examples/weather-real/README.md#source-and-preparation) | [Open-Meteo](https://open-meteo.com/) under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/), using modified 2024 ERA5 data from the Copernicus Climate Change Service. |
| [Glasgow CSV and distance chart](../examples/transit-real/README.md#snapshot-and-attribution) | UK Department for Transport, NaPTAN data © Crown copyright, [OGL v3.0](https://www.nationalarchives.gov.uk/doc/open-government-licence/version/3/). |
| [New England GeoParquet and area chart](../examples/boundaries-real/README.md#source-and-optional-rebuild) and [Pacific Coast CSVs and map](../examples/join-real/README.md#sources-and-optional-rebuild) | Made with Natural Earth. The [source terms](https://www.naturalearthdata.com/about/terms-of-use/) describe its map data as public domain. The root README reuses the Pacific Coast map. |

The [weather benchmark](../benchmarks/weather.md), [cache experiment](../benchmarks/h3-cache.md)
and [two comparison charts](../benchmarks/compare_geospatial.md) use the
same weather snapshot. Keep source links, changes, license references and
the Copernicus disclaimer with any distributed extracts, results and
figures. The PNG footers abbreviate the credits. Check standalone copies
against the guides and [Open-Meteo attribution instructions](https://open-meteo.com/en/licence)
before release.

## Dependency evidence

The reproducible [Linux x86-64 Cargo inventory](evidence/cargo-inventory-linux-x86_64.json)
records the declared license expressions for 57 packages in the filtered
root lockfile graph, including the two workspace packages. All 57 declare an
expression. Recreate it with `python3 -B scripts/inventory-rust.py`; this
requires cached locked dependencies and a matching Rust installation. It
describes package metadata, including build dependencies, not the exact
contents or license obligations of an assembled binary. Native libraries,
other targets, Python dependencies and the spike lockfiles are excluded.

On 2027-01-01, `cargo-audit` 0.22.1 checked the root lockfile against
[RustSec advisory database](https://github.com/RustSec/advisory-db) revision
`013a20c60ebd033bb2a202ec0b133343eb0e54df`, the `main` head returned by
`git ls-remote` at the time. The downloaded [revision archive](https://github.com/RustSec/advisory-db/archive/013a20c60ebd033bb2a202ec0b133343eb0e54df.tar.gz) had SHA-256
`ade9da0f3f5d2c1ad897fa6a1f8719217cf3a17c7647060858dbc075feed7c56`.
Its tar header names the same commit. All 1,744 extracted files matched the
archive, and the offline check reproduced the saved JSON byte for byte.
The [raw result](evidence/cargo-audit-2027-01-01.json) reports 61 lockfile
packages, 1,726 advisories, no matched vulnerabilities and no warnings.
It was run without target filters or ignored advisory IDs:

```sh
cargo audit --db /path/to/pinned/advisory-db --no-fetch --stale --json
```

The result does not cover unknown or unreported vulnerabilities, native
DuckDB and GEOS binaries, Python tools, additional lockfiles, future
advisories or licensing obligations. The extracted directory had no Git
history. The report's `last-commit` and `last-updated` fields are null and
`--stale` allows an outdated database. Neither the tar header nor the report
authenticates the source. Repeat with a verified, current database for a
release candidate.

The working [Cargo.lock](../Cargo.lock) SHA-256 was
`eaea1e921efd7f2a2236eae78efe37a03e88eb78247b2e70c81fb1c9248adcba`.
The two workspace packages resolve alongside 59 registry packages. All 59
cached `.crate` archives matched the lockfile SHA-256 values. Reading their
packaged `Cargo.toml` files yielded the following declarations.

| Packages | Declared terms to review |
| ---: | --- |
| 43 | `MIT OR Apache-2.0` in either order |
| 5 | MIT, including `libduckdb-sys` 1.20001.0 |
| 2 | BSD-3-Clause for `h3o` 0.12.0 and `h3o-bit` 0.1.2 |
| 1 | `MIT AND Apache-2.0` for `polars-parquet-format` 0.1.0 |
| 1 | `(MIT OR Apache-2.0) AND Unicode-3.0` for `unicode-ident` 1.0.27 |
| 1 | Zlib for `zlib-rs` 0.6.10 |
| 6 | Other alternatives or legacy syntax for `adler2`, `filetime`, `linux-raw-sys`, `memchr`, `miniz_oxide` and `rustix` |

To inspect the Linux resolution offline, run
`cargo metadata --locked --offline --format-version 1 --filter-platform x86_64-unknown-linux-gnu`.
This produced 55 external packages, excluding four Windows entries. Review
the actual linked and bundled components, including Rust runtime code, build
tools and vendored subcomponents. Record choices for alternatives, preserve
conjunctive terms and assemble the SBOM and notices for each artifact.
The three spike lockfiles, Python tooling and independent reference tools
need separate inventories if included in public materials.

The [installer](../scripts/install-linux.py) copies DuckDB 2.0.1.
[Setup](../scripts/setup-duckdb.sh) pins the archive and shared library
digests. Obtain the native build provenance, embedded component list and
redistribution terms separately from the Rust binding. The [embedding
review](adr/0002-duckdb-embedding.md) also discusses the separate Spatial
extension, which the installer omits. Polygon and join jobs use system
GEOS 3.12.1. This host's `/usr/share/doc/libgeos-c1t64/copyright` lists
`LGPL-2.1+` and file-specific terms. Review the actual runtime arrangement
and revisit obligations before bundling any system library.

## Initial local history check

All three local refs (one branch and two remote-tracking refs) initially
pointed to `c45a760`. The checkout was non-shallow and had no tags. Gitleaks
8.21.2 with default rules reported **34 commits scanned and no findings**.
Repeat from the repository root in Bash with a trusted full local checkout.
The filter keeps matched text and filenames out of logs.

```bash
set -euo pipefail
gitleaks version
git rev-parse --is-shallow-repository
git rev-list --all --count
test ! -e .gitleaks.toml && test ! -e .gitleaksignore || exit 2
env -u GITLEAKS_CONFIG -u GITLEAKS_CONFIG_TOML gitleaks git . \
  --log-opts='--all --full-history --root -m' --ignore-gitleaks-allow \
  --exit-code=42 --no-banner --no-color --redact=100 2>&1 |
  grep -Eo '[0-9]+ commits scanned|no leaks found|leaks found: [0-9]+'
```

Stop on a shallow checkout, scan error, count mismatch or finding. A clean
pattern scan of local Git diffs cannot prove absence of secrets. It does not
cover uncommitted changes, unfetched refs, unreachable objects or release
archives. Review commit and tag metadata, binary contents, private URLs,
personal information and proprietary material separately. Exclude local Git
bundles and download metadata from packaging. Before opening access, repeat
on every intended public ref and inspect the exact staged artifacts. Triage
findings privately, revoke or rotate any exposed credentials and rescan after
remediation. Record the candidate digest, reviewer and disposition for each
open item in the [M4 review](m4-progress.md).
