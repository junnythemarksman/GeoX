# M4 security and privacy review

On 2027-01-01 this review covered the uncommitted Linux x86-64 working tree
for a single trusted local operator. The public preview gate remains open.
The checks below exercise specific contracts. Independent review of a fixed
release revision and platform remains outstanding.

## Trust boundaries

- **Installation.** The [installer](../scripts/install-linux.py) depends on a
  trusted checkout, build environment, toolchain, cache, system libraries and
  destination parent. The [bootstrap script](../scripts/setup-duckdb.sh)
  checks the archive before extraction and the shared library against pinned
  SHA-256 values. The installer verifies the copied library and builds offline.
  Local checksums cannot authenticate the source or detect changes at launch.
  Keep the prefix private and fixed. This review used an existing verified
  library and did not test downloading or a fresh host.
- **Project.** Review generated programs, dataset bindings and requested roots
  against the operator's authorization. The [local grant](../spec/manifest.md#policy)
  covers the project, so keep unrelated files and hard links out of it.
  The parent CLI, manifest and source reads, formatting and installer run
  outside the worker sandbox. Static checks confer no permissions. Scope
  incremental sessions to one project and trust boundary because source,
  manifest bytes and diagnostics may remain in memory.
  On Linux, manifest loading pins and verifies the project and manifest before
  reading; it relies on trusted `/proc/self/fd`. Nested targets also require
  `openat2` and cannot cross mount points below the project. Concurrent writes
  to the same file can still produce a mixed read. See the
  [manifest contract](../spec/manifest.md#paths).
- **Worker.** Use matching trusted binaries through the CLI. The launcher
  pins inputs, restricts file access and denies worker networking even when
  requested. DuckDB disables automatic extension loading before staging and
  locks down external access before evaluation. The parent trusts the worker's
  reported digests. The [sandbox limits](worker-lockdown.md) leave metadata
  visible, permit mixed-time copies during concurrent edits and do not bound
  whole-job resource use. Use stable authorized inputs, including both sides
  of a join. Hostile tenants and arbitrary untrusted binary files are outside
  the supported profile. The [whole-job resource review](m4-whole-job-resources.md)
  describes the available controls and the remaining aggregate limits.

## Handling location data

Treat plans, diagnostics, worker traffic, previews and outputs as sensitive.
Plans can include literals, zones and policy roots. A preview processes full
inputs and displays records. Treat instruction-like strings in data as inert.
Run manifests expose schemas, counts, timing and linkable fingerprints, even
for files containing undeclared columns. The bundled worker omits internal
error text from failed protocol replies, and the CLI also suppresses it.
Avoid logging the private protocol; a different configured worker is trusted.

Use synthetic fixtures for shared tests. Before using real data, establish
authorized fields, aggregation thresholds, recipients and retention for all
copies, including stdout and reports. Sparse cell and time combinations may
identify individuals. GeoX supplies no anonymity or suppression guarantee.
Use a private output directory and check permissions before sharing. On Linux
[`run` now requests mode `0600`](../src/publish/fresh.rs) for every result
format, including during staging. Previously it requested `0666`. The umask
or directory ACL can restrict owner access further. This change leaves
existing files and redirected stdout untouched. Directory entries, reports
and previews still need protection.

## Ubuntu 24.04 reassessment

On 2027-01-01 the following checks passed offline on a prepared Ubuntu
24.04.5 x86-64 WSL2 host with Rust 1.95.0, DuckDB 2.0.1, GEOS 3.12.1,
Python 3.12.3 and PyArrow 23.0.0. The working tree was based on
`b5207630d5d3b21beb12b3134b4455aceea126d5`. The tracked CLI and worker
source, Cargo manifests and lockfile, installer and DuckDB setup script
matched the [fresh guest revision](m4-clean-host.md#installation-reassessment)
`6018099`. The additional spatial privacy assertions below ran locally
with matching debug binaries. They postdate the guest run.
Use the [CI prerequisites](ci.md#repeat-on-a-prepared-host) and set
`GEOX_DUCKDB_LIB_DIR` to the verified library directory.

```sh
unset GEOX_WORKER
export RUSTC_WRAPPER=""
scripts/setup-duckdb.sh --verify "$GEOX_DUCKDB_LIB_DIR/libduckdb.so"
cargo build --locked --offline -p geox -p geox-worker
cargo test --locked --offline -p geox --test sandbox
cargo test --locked --offline -p geox-worker tests::lockdown
cargo test --locked --offline -p geox --test it agent_skill
python3 -I fixtures/first-run/acceptance.py "${CARGO_TARGET_DIR:-target}/debug/geox"
python3 -I scripts/test_install_linux.py
python3 -B fixtures/spatial-alpha/check_join.py "${CARGO_TARGET_DIR:-target}/debug/geox"
python3 -B fixtures/spatial-alpha/vector.py "${CARGO_TARGET_DIR:-target}/debug/geox"
```

- Ten [launcher cases](../tests/sandbox.rs) covered denied sockets,
  sibling files, extra descriptors, worker environment, process lifetime,
  input pinning, file limits, nested manifest paths and fail-closed setup.
  Five [worker cases](../worker/src/tests/lockdown.rs) covered remote reads,
  extension installation, FIFO rejection, snapshot size and failure redaction.
- The [first-run suite](../fixtures/first-run/acceptance.py) exercised a
  network request in a manifest, instruction-like text in a CSV, a projected
  record, an undeclared field and a malformed trailing row. Both execution
  modes denied network access in the effective policy. Selected text survived
  only in the expected records. Markers stayed out of execution metadata and
  failures, stderr stayed empty and failed execution published no records.
  This checks CLI behavior only. Agent behavior requires separate evaluation.
- The [join suite](../fixtures/spatial-alpha/check_join.py) marked both
  GeoParquet point names and CSV zone labels. The selected values appeared
  in the preview row and published records. Execution metadata and errors
  omitted both markers and input filenames. Both commands rejected a combined
  input one byte above policy and four invalid zone files without returning
  results or creating files.
- Across 95 [vector checks](../fixtures/spatial-alpha/vector.py), every
  successful JSON, GeoJSON and GeoParquet publication had mode `0600` with
  a zero subprocess umask. Both spatial suites required empty stderr.
- The bundled skill test passed. Six installer and setup tests passed,
  covering invalid prefixes, existing paths, nonregular and incorrect libraries,
  cache conflicts and skill-version mismatches.

The [resource checks](m4-adversarial-review.md) distinguish file limits
from observations of process memory and CPU. Neither those observations
nor the worker limits establish a whole-job quota. Before release, repeat
these checks on the identified build, complete
independent adversarial input and resource testing, review dependency and
distribution provenance and obtain the responsible owners' security and
privacy decisions. No approval or hostile multi-user isolation is implied.
