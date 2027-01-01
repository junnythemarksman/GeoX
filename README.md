# GeoX

GeoX is a proposed declarative language for spatial programs written by AI agents and people. It is at an early stage. The `geox` command-line program formats, checks, plans, previews and runs GeoX source files and shows the documentation of the builtin functions. It runs programs on a local DuckDB engine. The language, the types and the commands can still change.

## The problem

Spatial code can run without an error and still return the wrong answer. A script may swap latitude and longitude. It may treat a buffer distance in degrees as meters. It may count raw GPS events as unique visitors.

GeoX aims to make errors like these visible before an expensive run where possible. It also aims to state unresolved uncertainty plainly.

## Example

The syntax and types shown here are a proposed contract. This is the [example program](fixtures/first-run/main.geox).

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

The program drops the row with no longitude and counts the other two events in one H3 cell. This is the [expected output](fixtures/first-run/expected.json).

```json
[{"cell":"822d57fffffffff","events":2}]
```

The count covers input events and does not measure unique people or visits.

## Status

The repository holds a plan, a compiler contract, the `geox` program, its worker, test fixtures and two backend experiments. The program implements `geox fmt [--check] <file>`, which rewrites a file in the canonical layout. It also implements `geox check <file>`, which checks names and types against the `geox.toml` in the current directory without opening the data. `geox plan <file>` runs the same checks and prints the typed [logical plan](spec/plan.md) with its semantic hash. `geox preview <file> --limit <rows>` prints a [read-only preview](spec/preview.md) with full validation. `geox run <file> --output <path>` executes the program and writes a JSON array. It also implements `geox docs search <query>` and `geox docs show <name>`, which work offline. They describe the proposed contract of each builtin function, and [this schema](spec/schemas/docs-v1.json) gives the shape of their JSON output. The offline command `geox agent skill` prints the [version-matched guide](skills/geox/SKILL.md) bundled with the compiler. It reports every other planned command as not implemented. GeoX is a working name that has not been cleared.

Apache-2.0 is the proposed license. No license has been granted, and there is no LICENSE file.

## Repository contents

- The [roadmap](GeoX_ROADMAP.md) describes the proposed language, architecture, milestones and risks.
- The [grammar](spec/grammar.ebnf) defines the syntax and the canonical layout.
- The [type rules](spec/types.md) define how names, types and nulls are checked.
- The [plan description](spec/plan.md) defines the logical plan and its semantic hash.
- The [compiler contract](spec/first-run.md) fixes the behavior of the example program and its diagnostic codes.
- The [fixtures](fixtures/first-run/README.md) hold inputs, expected outputs and programs that must be rejected.
- The [acceptance script](fixtures/first-run/acceptance.py) checks a GeoX command-line tool. It covers `check`, `plan` and `run`.
- The [backend spike](spikes/duckdb-h3/README.md) tests DuckDB, its Spatial extension and a Rust H3 function on the fixtures.
- The optional [Linux isolation probe](spikes/worker-isolation/README.md) tests a constrained synthetic worker fixture; it is not a sandbox for normal runs.
- The [first-run benchmark](benchmarks/README.md) records raw timings while checking the synthetic fixture.

## Run the example

`geox preview` and `geox run` start a second program named `geox-worker`, which holds the DuckDB engine. The other commands work without it. The setup below was written for Linux x86-64 and needs Rust. The script downloads the DuckDB library once and prints the folder that holds it.

```sh
scripts/setup-duckdb.sh
GEOX_DUCKDB_LIB_DIR=/absolute/path/to/that/folder cargo build --locked -p geox -p geox-worker
```

For a later offline build, the pinned Rust toolchain, Cargo dependencies and DuckDB library must already be present. While online, `cargo fetch --locked` fills the Cargo cache. Then use `GEOX_DUCKDB_LIB_DIR=/absolute/path/to/that/folder cargo build --locked --offline -p geox -p geox-worker`. The offline build fails if a required dependency is missing; it does not download one.

Run the example in its project folder. The folder for the result must exist.

```sh
cd fixtures/first-run
../../target/debug/geox preview main.geox --limit 1 --json
mkdir -p out
../../target/debug/geox run main.geox --output out/result.json
```

The preview prints the first output row and reports whether more rows exist. It reads the full input and can expose sensitive data on stdout. It writes no files.

On Linux, Ctrl+C cancels an executing run or preview. See the [cancellation rules](spec/run.md#cancellation) for publication and cleanup limits.

For `geox run`, add `--json` to print the counts and [run manifest](spec/run.md) on stdout. The result file still holds just the records. Use a stable input file. The worker reads it again for the hash after staging the data, and concurrent writes can make the two reads disagree.

GeoX looks for `geox-worker` in the folder of the `geox` program. Set `GEOX_WORKER` to an absolute path to use another one. GeoX never searches the current directory or `PATH` for it, and it downloads nothing during a run.

The [acceptance script](fixtures/first-run/acceptance.py) runs every fixture.

```sh
python3 fixtures/first-run/acceptance.py target/debug/geox
```

### What a run may do

The person who runs the command grants the current directory and no network. The [policy](spec/manifest.md#policy) in `geox.toml` can only narrow that grant.

- The dataset must lead into `policy.read_roots` and the result into `policy.write_roots` after all symbolic links are followed.
- The result never replaces the source file, the manifest or a dataset of the manifest.
- `max_input_bytes`, `max_output_rows` and `timeout_ms` stop a run that exceeds them.
- The engine may use 1 GiB of memory and its reply may hold 64 MiB. These two limits are fixed.
- The result is written to a temporary file and then renamed. A failed run leaves an existing file unchanged.
- A program whose result the language does not define yet is refused with `GX-RUN-005`. One example is a sort that leaves ties. The [plan description](spec/plan.md#unspecified-points) lists these points.

These checks do not make it safe to run hostile programs or data. The worker has the rights of the user who starts it, and no sandbox of the operating system confines it. Another process that changes links or folders during a run can still redirect a read or a write.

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

## Next milestones

These milestones are plans, and each one has to pass its release gate in the roadmap.

1. The compiler backbone holds the parser, formatter, type checks and typed plan. These parts exist, but the milestone has not been signed off.
2. The local vertical slice runs the example through DuckDB and H3 with policy limits and safe output publication. `geox run` exists, but the milestone has not been signed off.
3. The spatial alpha adds coordinate reference systems, geometry types, spatial joins and GeoParquet support.

The [milestone section of the roadmap](GeoX_ROADMAP.md#12-milestones-and-release-gates) gives the full list and the gates.
