# M4 release rights and history review

The owner has since selected **Locyx** as the project name. The GeoX naming
observations and decisions below are historical. Locyx has not received a
trademark, registry or namespace clearance; reassess it for the intended
release and markets before public release approval.

**Publication remains blocked.** See the [current review](#current-review)
for covered files, the registry conflict and remaining decisions. Historical
checks below apply only to the revisions and artifacts identified there.

The owner selected Apache-2.0 for GeoX. The root [LICENSE](../LICENSE)
and package metadata record that decision. Review third-party materials
separately for each proposed distribution.

After reviewing preliminary [naming options and lookup results](m4-naming-options.md),
the owner chose to keep GeoX for the public preview. The existing uses and
namespace questions below still require review and a clearance decision
before release; the owner's preference does not establish naming rights.

On 2027-01-02 the project owner confirmed that they had verified the
necessary ownership or permissions to publish the project's code,
documentation, examples and contributions, including any employer-owned
work. This is an owner attestation, not an independent chain-of-title audit
or a substitute for the separate third-party notice and naming reviews below.

## Current review

On 2027-01-02 the [Cargo sparse index](https://index.crates.io/ge/ox/geox)
returned an existing `geox` package, including version 0.1.0 published on
2021-10-22. The [worker lookup](https://index.crates.io/ge/ox/geox-worker)
returned HTTP 404. That response does not establish availability. Both
workspace manifests set `publish = false`. [PyPI](https://pypi.org/project/geox/)
also identifies a different project. The [Hungarian mapping company](https://geox.hu/en/about-us/)
and [property analytics API](https://api.geox.ai/) describe overlapping
geospatial applications. The local PATH contained neither executable and the
local MIME globs had no `.geox` mapping. These observations are host-specific.

Use the qualified [junnythemarksman/GeoX repository](https://github.com/junnythemarksman/GeoX)
in [installation instructions](install-linux.md) and avoid bare registry
install commands. The private installer uses a caller-selected prefix and
does not register file associations. This reduces installation confusion
while preserving the chosen name. The owner still needs to resolve the
public naming risk for the intended markets. No trademark clearance or
registry control is inferred.

The [notice index](../THIRD_PARTY_NOTICES.md) and supporting files now
ship in both private installation modes under `share/geox`. The installer
includes them in `SHA256SUMS`. The following checks passed on a working tree
based on `c0684535d7fecbd43a49d01a220753041fcfdc8e`.

| Check | Evidence and limit |
| --- | --- |
| Local history | Gitleaks 8.21.2, using the [redacted command below](#initial-local-history-check), reported 64 commits scanned and no findings across all local refs. HEAD had 61 commits. This excludes uncommitted work, unfetched refs and release archives. |
| Source snapshot | A separate redacted `gitleaks dir` check with default rules and inline allow comments disabled found no matches in a temporary copy of 474 regular files listed by `git ls-files --cached --others --exclude-standard`. This included in-progress edits, excluded ignored files, and predates later edits. Repeat on the frozen candidate. |
| Data | The [52-file manifest](evidence/source-assets.sha256) covers 19 example assets, 17 fixture files, seven benchmarks and figures, seven public evaluation JSON files and two PROJJSON definitions. Both CRS files matched offline `projinfo` output. Checksums identify reviewed bytes and cannot establish permission. |
| Rust | The [Cargo appendix](evidence/LICENSES-cargo.md) covers 110 license and copyright files in 52 byte-distinct groups from the 55 Linux registry packages. The [inventory](evidence/cargo-inventory-linux-x86_64.json) matched fresh locked offline metadata. The two historical draft checks also reproduced the 148-entry registry inventory, H3 reference notice and 20 supplementary text hashes. |
| Native | The [native appendix](evidence/LICENSES-native.md) reproduces the DuckDB license, two source subtree licenses, 27 third-party notices or licenses and the Ubuntu GEOS package credits with LGPL 2.1. The source archive matched the pinned digest below. The cached library matched the setup script's separate pin. This does not prove the library's entire build composition. |
| Installation | All 14 installer tests passed, including checksum inclusion and byte identity for the notice index and supporting files in both modes. Missing native notices abort installation and remove the incomplete prefix. The notice generator also refused substituted archives and a directory symlink to synthetic private data. |

Recheck from a clean checkout with Python 3.11+ and the cached Linux Cargo
archives. The native step uses the [pinned DuckDB source archive](https://codeload.github.com/duckdb/duckdb/tar.gz/8d78114e90a53823803660bf821f6073ac87da8c)
and the matching Ubuntu GEOS packages. The archive is a review input only.
An installation uses the checked-in appendices without network access.

```bash
set -euo pipefail
python3 -B scripts/inventory-rust.py | cmp - docs/evidence/cargo-inventory-linux-x86_64.json
python3 -B scripts/release-notices.py | cmp - docs/evidence/LICENSES-cargo.md
python3 -B scripts/release-notices.py --assets | cmp - docs/evidence/source-assets.sha256
sha256sum --check --quiet docs/evidence/source-assets.sha256
python3 -B scripts/release-notices.py --native "$DUCKDB_SOURCE_ARCHIVE" | cmp - docs/evidence/LICENSES-native.md
python3 -B scripts/test_install_linux.py
```

The Linux test job enforces the first three comparisons. Review changes to
the underlying assets, license texts and attribution before refreshing the
files. The script limits source checks to CSV, JSON, Parquet and PNG files
in the documented public directories. New asset types or directories need
explicit review.

After the [ELF review](evidence/m4-binary-notice-review.md), the private
installer gained [offline runtime notices](runtime-notices/README.md) for
Rust 1.95.0, five additional dependency versions, CLDR 48, UCD 17.0.0,
ICU data and IANA 2026f. It checks the pinned manifest and each installed
file in both modes. Tests cover altered manifests and substitutions for
addr2line, miniz_oxide and ICU data. The source digests and unresolved
upstream build correspondence are documented in the runtime guide.

## Decisions still needed

| Owner | Evidence and action before publication |
| --- | --- |
| Project owner and counsel | The owner selected Apache-2.0; both [CLI](../Cargo.toml) and [worker](../worker/Cargo.toml) record it and still disable publishing. The owner has attested to verified publication permissions as described above. Git metadata does not independently establish chain of title. Review imports, generated material, notices and contribution terms for the intended distribution. |
| Naming owner | The [roadmap](../GeoX_ROADMAP.md) flags an independent identity at `geox.dev`; the limited search below found additional overlapping uses. Check relevant jurisdictions, domains, GitHub organization and repository, target registries including crates.io, both executable names and the `.geox` association. Record dated results and control of the chosen namespaces. Resolve conflicts before tagging and document any needed migration. |
| Data owner | Trace [first-run](../fixtures/first-run/README.md) CSV and Parquet files, [UTC](../fixtures/mobility-utc/README.md) events, [spatial vectors](../fixtures/spatial-alpha/README.md) including H3 C reference output, benchmark results and evaluation samples to generators or permitted sources. Confirm redistribution and attribution per asset. Keep private trials, seeds, raw captures and identifying machine details out of public artifacts. |
| Data and release owners | The [vector contract](../spec/vector.md) traces the two [embedded CRS definitions](../worker/src/input/crs/) to PROJ 9.4.0. Review the underlying EPSG and OGC data terms, attribution and permitted reuse in source, executables and emitted GeoParquet metadata. |
| Release owner and counsel | Decide whether to distribute source alone or also redistribute binaries. Check the final artifact, SBOM and [included notices](../THIRD_PARTY_NOTICES.md). Binary review still includes H3 attribution, Thrift lineage, Rust runtime components, DuckDB generated and file-level terms, and GEOS replacement requirements. |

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

A subsequent local scan on 2027-01-01 used the same Gitleaks 8.21.2
command and scanned 42 commits with no findings. The checkout was non-shallow
and all local refs pointed to `b5207630d5d3b21beb12b3134b4455aceea126d5`.
This later observation covers local history through that commit only; it
does not verify the remote's current refs or uncommitted changes. Repeat the
scan and artifact review at the candidate revision.

On 2027-01-02, after the authorized attribution rewrite, the local default
branch at `13acc016df12acd16e3768d05be37b41dbf5c2ae` contained 48 reachable
commits and two distinct author email addresses. All local refs, including
the private backup of the pre-rewrite history, contained 51 commits. A
Gitleaks scan using the command below reported 51 commits and no findings.
The scan covers those local Git objects, not untracked trial archives, other
unfetched or hidden refs, release artifacts, or later changes. This evidence
does not establish authorship rights or the absence of secrets. Repeat the
review for the final candidate and its actual distribution artifacts.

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

## Private installation review

On 2027-01-01 a fresh [offline install](install-linux.md) with
`--with-geos` passed the first-run and join checks on a prepared Ubuntu
x86-64 host. The [saved SHA256SUMS](evidence/install-linux-x86_64-2027-01-01.sha256)
verified all 54 entries. The manifest itself was the 55th file. The 50
copied reference files matched the checkout. The remaining entries were
`versions.json`, two executables and DuckDB. The fixed prefix affects
binary hashes. Repeat with the final source, prefix and build environment.
The installation includes the first-run fixtures and GeoX license. Other
examples, benchmarks, evaluations and spike sources need separate review
for source publication.

The [third-party notice draft](evidence/third-party-notice-draft.md)
preserves the H3 conditions and disclaimer, candidate Apache Thrift and
Parquet Format notices, the variable-length integer encoder's MIT notice
and separate DuckDB binding and native licenses. It now also includes the
MIT-only `winnow`, `zmij` and `libm` package texts, the pinned `zmij`
upstream notice, and identified `libm` source credits. Its offline check
verified 20 draft texts, seven packaged licenses against checksum-matched
locked archives, and 53 `libm` copyright headers. The historical installation
omitted this draft. Current private installations include it for review.

### Rust and native code

The following filter returned 30 distinct external packages on ordinary
dependency edges across the two binaries. Review all 55 Linux packages for
generated or embedded material. Neither graph shows what the linker kept.

```sh
cargo tree --workspace --locked --offline --target x86_64-unknown-linux-gnu \
  --edges normal,no-proc-macro --prefix none --format '{p}' |
  awk '/^[^ ]+ v[0-9]/ && !/^geox(-worker)? / {print $1,$2}' | sort -u
```

* `nm -C` found h3o symbols in the worker and polars-parquet-format
  symbols in the CLI. The two H3 license texts agree with upstream at
  the packaged commits. Both lack the referenced copyright line.
  Confirm the attribution with upstream. The Thrift and Parquet notices
  came from the generator recipe's pinned sources. Confirm the lineage
  of the adapted runtime separately under [Apache §4](https://www.apache.org/licenses/LICENSE-2.0#redistribution).
  Preserve the file-level math credits identified by
  [libm](https://docs.rs/crate/libm/0.2.16/source/LICENSE.txt).
* Both binaries contained the following Rust library source paths.
  All five crate archives matched the checksums in the [Rust 1.95.0
  library lockfile](https://github.com/rust-lang/rust/blob/59807616e1fa2540724bfbac14d7976d7e4a3860/library/Cargo.lock)
  (SHA-256 `24ee3436f747470180e01a14bb9dea54eba96be15f65ab0407922a7132de84b4`).
  GeoX's lockfile has none of these exact versions. This toolchain's
  `share/doc/rust/COPYRIGHT-library.html` lacks entries for addr2line
  and miniz_oxide. Include these in the runtime review alongside the
  standard library itself. Embedded paths give a lower bound on coverage.

| Rust library dependency | License files in the matching archive |
| --- | --- |
| [addr2line 0.25.1](https://docs.rs/crate/addr2line/0.25.1/source/) | LICENSE-APACHE and LICENSE-MIT |
| [gimli 0.32.3](https://docs.rs/crate/gimli/0.32.3/source/) | LICENSE-APACHE and LICENSE-MIT |
| [hashbrown 0.16.1](https://docs.rs/crate/hashbrown/0.16.1/source/) | LICENSE-APACHE and LICENSE-MIT |
| [miniz_oxide 0.8.9](https://docs.rs/crate/miniz_oxide/0.8.9/source/) | LICENSE, LICENSE-APACHE.md, LICENSE-MIT.md and LICENSE-ZLIB.md |
| [rustc-demangle 0.1.27](https://docs.rs/crate/rustc-demangle/0.1.27/source/) | LICENSE-APACHE and LICENSE-MIT |

```sh
for file in "$prefix/bin/geox" "$prefix/bin/geox-worker"; do
  strings "$file" | grep -Eo '/rust/deps/[^/ ]+/src/' | sort -u
done
```

Running `readelf -d` on each ELF file showed direct dependencies on
`libgcc_s.so.1`, `libc.so.6` and `ld-linux-x86-64.so.2` in all three.
The worker also lists `libm.so.6` and `libduckdb.so`. DuckDB additionally
lists `libm.so.6`, `libdl.so.2`, `libpthread.so.0` and `libstdc++.so.6`.
Only DuckDB is copied into `lib/`.

The [release metadata](https://api.github.com/repos/duckdb/duckdb/releases/tags/v2.0.1)
for `duckdb-shared-libs-linux-amd64.tar.gz` matched the [setup script's](../scripts/setup-duckdb.sh)
archive digest. The installed library matched its separate pin. Using
that library's C API on a fresh in-memory database, `PRAGMA version`
reported v2.0.1 at `8d78114e90`. The following query showed five
statically linked extensions, all v2.0.1, including `autocomplete`,
`core_functions`, `icu`, `json` and `parquet`. Spatial was absent.

```sql
SELECT extension_name, loaded, installed, install_mode, extension_version
FROM duckdb_extensions() WHERE installed OR loaded ORDER BY 1;
```

The matching [source archive](https://codeload.github.com/duckdb/duckdb/tar.gz/8d78114e90a53823803660bf821f6073ac87da8c)
had SHA-256 `09b5c7757b41427da38f001d80fb51726deffe9367cff92ac92210d8bbeb7dbe`.
All 38 files whose basenames started with LICENSE, NOTICE, COPYRIGHT or
COPYING matched the [Git tree](https://api.github.com/repos/duckdb/duckdb/git/trees/8d78114e90a53823803660bf821f6073ac87da8c?recursive=1)
blob IDs, including 27 under `third_party/`. This comparison cannot
authenticate the build or establish exactly which files contributed.
Keep the [native MIT notice](https://github.com/duckdb/duckdb/blob/v2.0.1/LICENSE)
(2018–2026) separate from the Rust binding's (2021–2026).
Reconcile the [Parquet build inputs](https://github.com/duckdb/duckdb/blob/v2.0.1/extension/parquet/CMakeLists.txt)
including Snappy, LZ4, Brotli and Thrift, the [t-digest notices](https://github.com/duckdb/duckdb/blob/v2.0.1/third_party/tdigest/NOTICES),
and [generated Unicode, CLDR and time zone data](https://github.com/duckdb/duckdb/blob/v2.0.1/extension/icu/README.md)
with upstream build records and applicable file-level terms.
The [collation source](https://github.com/duckdb/duckdb/blob/v2.0.1/extension/icu/collation/generated/collation_data.cpp)
names CLDR 48 and UCD 17.0.0. The [time zone source](https://github.com/duckdb/duckdb/blob/v2.0.1/extension/icu/datetime/generated/tz_data.cpp)
names the Unicode redistribution of IANA 2026f.
DuckDB's [generated Parquet code](https://github.com/duckdb/duckdb/blob/v2.0.1/third_party/parquet/parquet_types.cpp)
names Thrift Compiler 0.22.0. Its [C++ runtime](https://github.com/duckdb/duckdb/blob/v2.0.1/third_party/thrift/thrift/protocol/TProtocol.cpp)
also refers to an absent NOTICE. The [Apache Thrift 0.22.0 notice](https://github.com/apache/thrift/blob/v0.22.0/NOTICE)
matches the draft's Thrift text byte for byte. Verify the vendored
runtime revision independently of the compiler and Rust crate.

The [worker](../worker/src/functions/spatial.rs) loads system GEOS with
`dlopen` and requires [exact paths and a version string](../src/spatial.rs).
Both Ubuntu GEOS packages (`libgeos-c1t64`, `libgeos3.12.1t64`) were
`3.12.1-3build1`. The former's packaged copyright lists LGPL-2.1+
and file-specific terms. Assess [LGPL 2.1 §§5–6](https://spdx.org/licenses/LGPL-2.1-or-later.html)
including notice, license copy, user modification and whether these pins
allow a compatible replacement. Reassess source obligations if bundling GEOS.

### Reference systems and fixture data

Ubuntu `proj-bin` and `proj-data` 9.4.0-1build2 reproduced both files
byte for byte. The local `/usr/share/proj/proj.db` metadata identifies
EPSG v11.004 dated 2024-02-24. Its OGC CRS84 row references EPSG datum
6326. The exact CRS84 JSON bytes occurred in the worker and the EPSG:3857
bytes occurred in both binaries. The [writer](../src/run/geoparquet.rs)
serializes EPSG:3857 into projected exports and omits the CRS84 default.

```sh
PROJ_NETWORK=OFF projinfo OGC:CRS84 -o PROJJSON -q | cmp - worker/src/input/crs/crs84.json
PROJ_NETWORK=OFF projinfo EPSG:3857 -o PROJJSON -q | cmp - worker/src/input/crs/epsg3857.json
```

The [EPSG terms](https://epsg.org/terms-of-use.html) cover subsets,
require recognition of IOGP ownership and distinguish commercial added
value from selling the dataset. The [installed credit](../spec/vector.md#export-geoparquet)
links the terms. Review recipient notification, permitted changes,
OGC rights and how to accompany standalone exports with attribution.

All three installed Parquet fixtures reproduced from their matching
synthetic CSVs with PyArrow 23.0.0. This verifies encoding. The data owner
still needs to confirm the original rows and [H3 reference values](../fixtures/first-run/README.md#independent-reference).

```python
import csv
from pathlib import Path
import pyarrow as pa
import pyarrow.parquet as pq

for name in ("pings", "invalid-coordinate", "multi-cell"):
    base = Path("fixtures/first-run") / name
    with base.with_suffix(".csv").open(newline="") as f:
        rows = list(csv.DictReader(f))
    columns = ["lon", "lat"] if name == "pings" else ["lat", "lon"]
    data = {k: [float(r[k]) if r[k] else None for r in rows] for k in columns}
    output = pa.BufferOutputStream()
    pq.write_table(pa.table(data), output, compression="NONE", store_schema=name != "pings")
    assert output.getvalue().to_pybytes() == base.with_suffix(".parquet").read_bytes()
```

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
