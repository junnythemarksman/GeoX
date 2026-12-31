# GeoX

GeoX is a proposed declarative language for spatial programs written by AI agents and people. It is at the design stage and **has no compiler yet**. A `geox` command-line shell exists. It formats, checks and plans GeoX source files and shows the documentation of the builtin functions. It does not run GeoX programs.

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

The repository holds a plan, a compiler contract, test fixtures and a backend experiment. The `geox` shell implements `geox fmt [--check] <file>`, which rewrites a file in the canonical layout. It also implements `geox check <file>`, which checks names and types against the `geox.toml` in the current directory without opening the data. `geox plan <file>` runs the same checks and prints the typed [logical plan](spec/plan.md) with its semantic hash. It also implements `geox docs search <query>` and `geox docs show <name>`, which work offline. They describe the proposed contract of each builtin function, and [this schema](spec/schemas/docs-v1.json) gives the shape of their JSON output. It reports every other planned command as not implemented. GeoX is a working name that has not been cleared.

Apache-2.0 is the proposed license. No license has been granted, and there is no LICENSE file.

## Repository contents

- The [roadmap](GeoX_ROADMAP.md) describes the proposed language, architecture, milestones and risks.
- The [grammar](spec/grammar.ebnf) defines the syntax and the canonical layout.
- The [type rules](spec/types.md) define how names, types and nulls are checked.
- The [plan description](spec/plan.md) defines the logical plan and its semantic hash.
- The [compiler contract](spec/first-run.md) fixes the behavior of the example program and its diagnostic codes.
- The [fixtures](fixtures/first-run/README.md) hold inputs, expected outputs and programs that must be rejected.
- The [acceptance script](fixtures/first-run/acceptance.py) checks a GeoX command-line tool. The current build passes its `check` and `plan` steps and stops at `run`.
- The [backend spike](spikes/duckdb-h3/README.md) tests DuckDB, its Spatial extension and a Rust H3 function on the fixtures.

## Run the backend spike

The spike is the only part of the repository that does the example's computation. It runs one fixed query from Python and does not read GeoX source. It has no policy sandbox or output publisher.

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
2. The local vertical slice runs the example through DuckDB and H3 with policy limits and safe output publication.
3. The spatial alpha adds coordinate reference systems, geometry types, spatial joins and GeoParquet support.

The [milestone section of the roadmap](GeoX_ROADMAP.md#12-milestones-and-release-gates) gives the full list and the gates.
