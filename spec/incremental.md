# Incremental checks and affected tests

The accepted M4 preview boundary and its release-verification requirements
are recorded in the [parity scope decision](../docs/m4-incremental-parity.md).

## Static checks

Rust callers can keep one `geox::incremental::Session` per project and trust
boundary. The caller supplies a diagnostic filename and an immutable buffer
snapshot on **every** check. Use an absolute manifest path if the working
directory can change.

```rust
use geox::incremental::{Session, Status};

let mut session = Session::new("fixtures/first-run/geox.toml");
let source = b"from pings |> select lon";
let first = session.check("example.geox", source);
let second = session.check("example.geox", source);
assert!(first.result.is_ok());
assert_eq!(second.result, first.result);
assert_eq!(second.types, Status::Hit);
```

`Check.result` shares the typed program or the complete ordered diagnostics.
`Check.syntax` and `Check.types` report reuse separately.

| Status | Meaning |
|---|---|
| `Cold` | No result available for this filename and phase, including after eviction |
| `SourceChanged` | The source bytes differ, including comments and whitespace |
| `ManifestChanged` | The validated manifest bytes or resolved manifest changed |
| `Hit` | Reused this phase's result, including any diagnostics and byte spans |
| `Skipped` | Syntax or manifest errors blocked binding and type checking |
| `TooLarge` | The filename, source or manifest exceeded an admission limit |
| `Disabled` | `Session::uncached(path)` runs each reached phase afresh |

The session stores up to eight filenames in least-recently-used order, one
revision each. Syntax reuse requires the exact filename and bytes. Every
successful parse, including a syntax hit, goes through the ordinary
[manifest checks](manifest.md) again. Type reuse also requires equality of
both the bytes read by that loader and the full validated manifest, including
schema order, requested policy and resolved paths. A manifest error discards
the typed entry and is never cached. No timestamp is trusted. A session
belongs to its running compiler and builtin registry. Nothing is serialized
or shared across processes.

Filenames over 512 bytes and sources over 32 KiB bypass both caches.
Manifests over 32 KiB bypass type reuse. The same applies when their resolved
dataset paths and policy roots total over 256 KiB per entry, counting each
occurrence in platform path bytes. Even a short relative root expands to
include the project directory. Checks reporting over 32 diagnostics retain
no entry. These limits govern cache admission only. They impose no additional
language limits and give no hard ceiling on heap use during checking or
retention. A caller can retain shared results beyond eviction. Treat source
buffers, manifests and diagnostics as sensitive.

As with a clean check, concurrent edits can change paths during validation
or produce a mixed manifest read. Keep a stable project for a point-in-time
answer. Static checks never scan datasets or confer execution authority.
The CLI remains uncached. The session does not select runtime tests or
reuse plans, worker results or grants.

Run `cargo test --locked -p geox --test it incremental` for comparisons
against clean library checks and the first-run CLI fixtures. The tests
replace a valid buffer with each [grammar example](examples/README.md),
check it twice and restore the original source. These checks use the
first-run schema, so valid syntax can still give binding or type errors.

The [UTC fixture](../fixtures/mobility-utc/README.md) and all eight
programs in the five open-data examples run through static checks without
copying any datasets. Each of these projects goes through a same-size schema
edit and repair, including a change to the right-hand join schema. On a cache
hit the tests lower the typed program afresh and compare the full IR and
semantic hash or ordered diagnostics with a clean CLI plan. Release
verification still requires the complete suites.

## First-run preview tests

For a local editing loop on a prepared Linux x86-64 host, use Python 3.11+
and the [matching build](../README.md#run-the-example) from a trusted checkout.

```sh
python3 scripts/affected.py target/debug/geox --watch
```

The [runner](../scripts/affected.py) executes the first round immediately.
Edit a fixture between rounds, then press **Enter** to check again. Send
EOF to exit with the last round's status (0 for success, 1 for failure).
Without `--watch` it runs once. Add `--no-cache` to rerun every case every
round. Each line of stdout is one JSON report. Inspect `ok` and each
dataset's `ran`, `reasons` and `ok` under `cases`. A skipped case passed
in the preceding round with identical dependencies. Failures always retry.
If the runner cannot read a fixture or resolve the CLI, the round reports
`ok: false` and a top-level `error`, clears earlier passes and leaves
watch mode ready for another round.

The eight cases use [first-run](../fixtures/first-run/README.md) synthetic
data. Five check complete ordered preview rows, counts, sampling, display
limits and denial of writes and network access.
Three require a duplicate-header or invalid-coordinate diagnostic without
results. Each selected case checks the input binding, then runs the CLI
with an empty environment in a new temporary project containing the exact
source and input snapshots and a manifest rebound to that input. Keep the
template's `path = "pings.csv"` and `format = "csv"` lines. The script
ignores `GEOX_WORKER` and uses the worker beside the resolved CLI.

| Change | Cases rerun |
|---|---|
| One CSV or Parquet file | That dataset |
| Expected JSON | All datasets using those expected rows |
| `main.geox` or `geox.toml`, including schema and policy | All eight |
| CLI, worker, resolved libraries or build pins | All eight |
| Missing previous pass, including after failure | That case |

Each round reads the fixture bytes afresh. A missing file, symbolic link,
non-regular file or fixture over 1 MiB fails the round and clears selection
state. For the CLI, worker, loader and its listed libraries (including
DuckDB), runner, Cargo lockfile, Rust toolchain pin and DuckDB setup script,
the runner compares paths, resolved targets, file modes and SHA-256 digests.
If the CLI resolves but build identification fails, the runner tries every
case and retains no passes (`unknown_build`). It does the same if the source
contains `spatial_join` (even in a comment) or the TOML parser cannot
confirm a single `pings` dataset with only `Float64` or `Float64?` fields
(`outside_first_run`). This excludes polygon types even when spelled with
TOML escapes. There is no disk cache. The process keeps at most one round
of passing dependency snapshots and never serves cached records or reuses
permissions.

Keep the host, permissions, resource limits and tool installation stable
during each round. Rebuild both binaries before testing compiler changes.
Restart after changing the runner, Python environment or host configuration.
Selection cannot detect a stale build, transient resource failures or every
change in host behavior.

Run `python3 scripts/test_affected.py target/debug/geox` to compare selected
rounds with clean executions, including edits preserving size and mtime,
broken expectations, retries, repairs and invalidation of shared inputs.

## Ordered open-data tests

Use `--real` to select a separate matrix of three ordered CSV programs.
The watch controls, `--no-cache`, build identification and stable host
requirements above also apply here.

```sh
python3 scripts/affected.py target/debug/geox --real --watch
```

Each case is named by its source path relative to `examples/`. On every
round the runner reads the exact bytes of these dependencies. It checks
the same runner, binaries, libraries and pins as for first-run previews.

| Case | Shared inputs in the example directory | Expected records | Input / filtered / output |
|---|---|---|---|
| `usgs-earthquakes/cells.geox` | `geox.toml`, `earthquakes.csv` | `expected-cells.json` | 133 / 0 / 80 |
| `usgs-earthquakes/daily.geox` | `geox.toml`, `earthquakes.csv` | `expected-daily.json` | 133 / 0 / 30 |
| `weather-real/main.geox` | `geox.toml`, `weather.csv` | `expected.json` | 504 / 333 / 15 |

A query or expected-record edit reruns just that case. Every byte of a
manifest (including policy) or CSV affects every case in its directory,
including changes to unused columns. Missing, linked, non-regular or
oversized fixture files fail the whole round and clear previous passes.
The runner rejects a case outside this profile, including other dataset
bindings, a network request, a schema field other than non-null `String`,
`Float64`, `Int64` or `Timestamp<UTC,ms>`, or `spatial_join` anywhere in
the source. A failed case retries even without further edits.

## Spatial open-data tests

Use `--spatial` for five additional cases. Install the
[GEOS runtime](spatial-join.md#runtime-and-verification) for the polygon
and join cases. Choose one matrix per session. The same watch controls,
build checks, fixture limits and retry rules apply.

```sh
python3 scripts/affected.py target/debug/geox --spatial --watch
```

| Case | Data in the example directory | Expected records | Input / filtered / output | Order |
|---|---|---|---|---|
| `transit-real/main.geox` | `glasgow.csv` | `expected.json` | 45 / 31 / 14 | Unspecified |
| `boundaries-real/main.geox` | `states.parquet` | `expected.json` | 6 / 0 / 6 | Unspecified |
| `boundaries-real/map.geox` | `states.parquet` | `expected.json` and coordinate digest | 6 / 0 / 6 | Unspecified |
| `join-real/main.geox` | `places.csv`, `states.csv` | `expected.json` | 82 / 0 / 3 | Sorted |
| `join-real/pairs.geox` | `places.csv`, `states.csv` | `expected-pairs.json` | 82 / 0 / 79 | Sorted |

The transit case uses the CSV profile above. Both boundaries cases require
the bundled String and CRS84 MultiPolygon schema. Changes to the Parquet
file, manifest or expected areas rerun both programs. A source edit reruns
only that program.

The transit and boundary map cases publish both JSON and GeoJSON. The
runner checks each FeatureCollection against the expected properties and
geometries. Station points use longitude then latitude from the transit
reference. The map preview must match the [coordinate digest](../examples/boundaries-real/README.md#run-offline)
computed from the original rings by state. This digest is pinned in the
runner. The published files must preserve every vertex and its order,
even though state order is unspecified.

The joins require both declared CSV bindings. Edits to either input or
the shared `geox.toml` rerun both queries. Changes to a source or reference
affect only that query. Both preview and publication must report the two
sealed input hashes, sizes, datasets, formats, row counts (82 places and
three zones) and combined size. The join must produce 79 pairs, with three
unmatched places and no multiple matches.

The worker loads GEOS dynamically. Each round also checks the pinned
GEOS C and core library paths and the loader's dependency list for the
C library using the same file identities as for the CLI. Changes rerun
the polygon and join cases (`geos`). If identification fails, those cases
run each round without retaining passes (`unknown_geos`). Transit remains
eligible for selection. Runs requiring GEOS must report the pinned version.

## Open-data checks and limits

Both open-data matrices use a new temporary directory per selected case
containing only the captured source, manifest, input files and an empty
`out/`. The runner verifies the checked dataset, offline plan, complete
preview, published JSON records, counts, offline grant and plan, source,
input and output hashes. It also checks the run manifest's input hash
basis and the byte lengths of the input snapshot and published file.
The runner compares the ordered scan and zone fields with the manifest
and the checked output names and types with the plan. Each publication
must report the plan's operations, effects and full input and output
schemas, including field order, nullability and geometry axes.
For each format, a second publication at the same path must fail with
`GX-RUN-006` and leave the original file intact. The runner never reads
or writes the examples' own output directories.

The comparison preserves JSON numeric types and checks exact parsed
values, including distances and areas on the tested Linux build. Last-bit
floating-point differences on other hosts can fail these checks. For
unspecified order, the runner compares all records as a multiset, keeping
duplicate counts. It checks the reported ordering in every case.

Together the open-data matrices cover all eight bundled programs. These
checks start with the bundled data files. They do not run preparation
or reference scripts, verify upstream snapshots, exercise GeoParquet export
or cover the spatial edge suites. The same `scripts/test_affected.py`
command compares all three matrices with clean rounds, including edits
to either side of a join that preserve file size and mtime. It simulates
GEOS identification failure while the actual runtime remains installed
and checks detection of swapped coordinates in previews and GeoJSON.
Continue running the full
[acceptance suite](../fixtures/first-run/README.md#running-the-cases),
[open-data suites](../scripts/test-real-examples.py) and
[CI jobs](../docs/ci.md) independently for release verification.
