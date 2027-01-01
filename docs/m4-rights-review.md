# M4 release rights and history review

**Publication remains blocked.** This local review on 2027-01-01 covers
Git history through `c45a760c1c6c2d561ec5fe164dfe8bc95587349a` and the
working tree's dependency inventory. The tree contains uncommitted changes.
There is no immutable preview candidate or clearance decision.

The owner subsequently selected Apache-2.0 for GeoX. The root
[LICENSE](../LICENSE) and package metadata now record that decision. The
remaining ownership, third-party rights, naming and release reviews still apply;
the inventory and history observations below describe the earlier review.

## Decisions still needed

| Owner | Evidence and action before publication |
| --- | --- |
| Project owner and counsel | The owner selected Apache-2.0; both [CLI](../Cargo.toml) and [worker](../worker/Cargo.toml) record it and still disable publishing. One distinct author email and zero `Signed-off-by` trailers in the earlier local history establish no chain of title. Confirm authorship, employer and contributor permissions, imports and generated material across code, specs, docs, skills and examples. Review notices and contribution terms. |
| Naming owner | The [roadmap](../GeoX_ROADMAP.md) flags an independent identity at `geox.dev`. No external availability or trademark checks were performed here. Check relevant jurisdictions, domains, GitHub organization and repository, target registries including crates.io, both executable names and the `.geox` association. Record dated results and control of the chosen namespaces. Resolve conflicts and document any migration before tagging. |
| Data owner | Trace [first-run](../fixtures/first-run/README.md) CSV and Parquet files, [UTC](../fixtures/mobility-utc/README.md) events, [spatial vectors](../fixtures/spatial-alpha/README.md) including H3 C reference output, benchmark results and evaluation samples to generators or permitted sources. Confirm redistribution and attribution per asset. Keep private trials, seeds, raw captures and identifying machine details out of public artifacts. |
| Data and release owners | The [vector contract](../spec/vector.md) traces the two [embedded CRS definitions](../worker/src/input/crs/) to PROJ 9.4.0. Review the underlying EPSG and OGC data terms, attribution and permitted reuse in source, executables and emitted GeoParquet metadata. |

## Dependency evidence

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

## Local history check

All three local refs (one branch and two remote-tracking refs) pointed to
the commit above. The checkout was non-shallow and had no tags. Gitleaks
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
