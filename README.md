# GeoX

GeoX is an experimental declarative language for spatial analysis. People and AI agents can write a pipeline, check it against a declared schema and inspect its typed plan before reading the data. The current CLI runs local CSV and Parquet workflows through DuckDB, including point construction, H3 indexing and event counts.

Spatial code can run successfully and still answer the wrong question. GeoX makes choices about coordinate order, missing values and grouping explicit. The example below shows how two GPS events at the same location contribute to a single H3 cell.

## Status

**The M1 compiler and M2 local execution gates are back under review.** The parser, formatter, type checker, planner and local worker are implemented. The [first-run fixtures](fixtures/first-run/README.md) pass on Linux x86-64. Further checks reproduced three open issues.

- **Output paths.** A trailing slash on a filename (`out/report.json/`) can cause GeoX to overwrite `out/report.json`. The path `out/missing/../report.json` can overwrite the same file even when `missing` does not exist. Use a fresh output directory and a plain filename.
- **Empty schemas.** With an empty `[datasets.pings.schema]`, `from pings` passes `check` and `plan`, then fails at execution with `GX-RUN-001`.
- **Null diagnostics.** A null value in a field declared non-nullable can trigger `GX-RUN-001` where the expected diagnostic is `GX-SCHEMA-002`.

Use trusted local projects, data and binaries. The worker runs with the caller's permissions and has no OS sandbox. The [roadmap](GeoX_ROADMAP.md#12-milestones-and-release-gates) lists the gate criteria and plans for M3, including coordinate reference systems, geometry types, spatial joins and GeoParquet.

GeoX is a working name that has not been cleared. The language, types and commands can change. Apache-2.0 is the proposed license. No license has been granted, and there is no LICENSE file.

## Example

This [program](fixtures/first-run/main.geox) counts GPS events by H3 cell at resolution 2. The coordinates are longitude and latitude in degrees (OGC:CRS84).

```text
from pings
|> filter is_present(lon) and is_present(lat)
|> derive position = point(lon: lon, lat: lat)
|> derive cell = h3(position, resolution: 2)
|> summarize events = count() by cell
|> sort cell
```

The [project manifest](fixtures/first-run/geox.toml) binds `pings` to this synthetic input.

```csv
lon,lat
40,45
40,45
,45
```

The program drops the row with no longitude. It counts both remaining events, even though they share coordinates. Counting unique visitors would require a visitor identifier. The [expected output](fixtures/first-run/expected.json) contains one group.

```json
[{"cell":"822d57fffffffff","events":2}]
```

## Run the example

Start at the repository root on Linux x86-64. Use rustup with the [pinned Rust toolchain](rust-toolchain.toml). The [setup script](scripts/setup-duckdb.sh) downloads DuckDB 2.0.1 and verifies its checksum. The first build needs network access, a linker, `curl`, `sha256sum`, `tar`, `gzip` and `mktemp`.

```sh
scripts/setup-duckdb.sh
export GEOX_DUCKDB_LIB_DIR="${GEOX_DEPS:-$HOME/.cache/geox-deps}/v2.0.1"
cargo build --locked -p geox -p geox-worker
```

Build the CLI and worker from the same revision. For later offline builds, cache the dependencies with `cargo fetch --locked` while online, then add `--offline` to the build command with the same library path and toolchain.

Run this block from the repository root. The subshell returns you to that directory. If `fixtures/first-run/out` already exists, `mkdir` stops the example before it can overwrite a previous result.

```sh
(
  set -e
  cd fixtures/first-run
  ../../target/debug/geox fmt --check main.geox
  ../../target/debug/geox check main.geox
  ../../target/debug/geox plan main.geox
  ../../target/debug/geox preview main.geox --limit 1 --json
  mkdir out
  ../../target/debug/geox run main.geox --output out/result.json --json
  cat out/result.json
)
```

The [run manifest](spec/run.md) on stdout reports 3 input rows, 1 filtered row, 2 processed events, 1 group and 1 output row. The last command prints the records for comparison with the expected JSON above.

From the repository root, use Python 3 to check the CSV and Parquet fixtures in a temporary project.

```sh
python3 fixtures/first-run/acceptance.py target/debug/geox
```

### CLI reference

Run project commands in the directory containing `geox.toml`. Add `--json` for machine-readable output.

| Command | Behavior |
| --- | --- |
| `geox fmt <file>` | Rewrites the source in canonical form. Add `--check` to report formatting differences without rewriting the file. |
| `geox check <file>` | Checks syntax, names and types against the manifest without reading the dataset. |
| `geox plan <file>` | Performs the same checks and prints the typed [logical plan](spec/plan.md), semantic hash and requested policy. |
| `geox preview <file> --limit <rows>` | Validates the full result and prints up to 1,000 rows. The [preview](spec/preview.md) can expose sensitive data on stdout. |
| `geox run <file> --output <path>` | Writes a JSON array. With `--json`, stdout includes counts and the run manifest. |
| `geox docs search <query>`, `geox docs show <name>` | Search offline builtin documentation or inspect a signature and examples. See the [JSON schema](spec/schemas/docs-v1.json). |
| `geox agent skill` | Prints the [version-matched guide](skills/geox/SKILL.md) bundled with the compiler. |

Only `preview` and `run` need `geox-worker`. GeoX looks beside the CLI binary or uses the absolute path in `GEOX_WORKER`. On Linux, Ctrl+C cancels execution subject to the [publication and cleanup rules](spec/run.md#cancellation).

### Execution limits

The CLI grants access within the project directory and denies network access by policy. The [manifest policy](spec/manifest.md#policy) can narrow that grant. GeoX checks read and write roots and protects the source, manifest and declared datasets from output replacement. Use stable files and directories. Concurrent link changes can redirect access, and hashing reads the input again after staging.

The policy limits input bytes, output rows and elapsed time. DuckDB has a 1 GiB memory limit and the run reply has a 64 MiB limit. GeoX stages results before renaming them into place. If a sort leaves ties, GeoX reports `GX-RUN-005`. The [plan description](spec/plan.md#unspecified-points) lists other cases where the result is unspecified.

## Repository contents

- The [roadmap](GeoX_ROADMAP.md) describes the proposed language, architecture, milestones and risks.
- The [grammar](spec/grammar.ebnf) defines the syntax and the canonical layout.
- The [type rules](spec/types.md) define how names, types and nulls are checked.
- The [plan description](spec/plan.md) defines the logical plan and its semantic hash.
- The [compiler contract](spec/first-run.md) fixes the behavior of the example program and its diagnostic codes.
- The [fixtures](fixtures/first-run/README.md) hold inputs, expected outputs and programs that must be rejected.
- The [acceptance script](fixtures/first-run/acceptance.py) checks a GeoX command-line tool. It covers `check`, `plan`, `preview` and `run`.
- The [backend spike](spikes/duckdb-h3/README.md) tests DuckDB, its Spatial extension and a Rust H3 function on the fixtures.
- The optional [Linux isolation probe](spikes/worker-isolation/README.md) tests a constrained synthetic worker fixture.
- The [first-run benchmark](benchmarks/README.md) records raw timings while checking the synthetic fixture.

## Run the backend spike

The spike runs one fixed query from Python and does not read GeoX source. It has no policy sandbox or output publisher.

Start in `spikes/duckdb-h3` on Linux x86-64. The one-time bootstrap needs network access, Python 3.12 with venv, Cargo and a linker.

```sh
python3 -m venv .venv
. .venv/bin/activate
python3 -m pip install -r requirements.txt
python3 -c 'import duckdb; duckdb.execute("INSTALL spatial")'
cargo fetch --locked
```

With the dependencies and extension cached, run offline in that environment.

```sh
cargo build --locked --offline
python3 probe.py
```

The probe exits with an error if a dependency is missing or does not match the tested version. A fresh online bootstrap and macOS remain untested. The [spike README](spikes/duckdb-h3/README.md) lists the tested versions.
