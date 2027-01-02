# Locyx

**Locyx** is a coined name inspired by **location**, with an **“yx”** ending
that evokes spatial coordinates. It reflects the project's focus on working
with places and spatial data.

Locyx is an experimental declarative language for spatial analysis. People and AI agents can write a pipeline, check it against a declared schema and inspect its typed plan before reading the data. The current CLI runs local CSV and Parquet workflows through DuckDB, including point construction, H3 indexing and hierarchy, event counts and explicit Web Mercator point transforms.

Spatial code can run successfully and still answer the wrong question. Locyx makes choices about coordinate order, missing values and grouping explicit. The example below shows how two GPS events at the same location contribute to a single H3 cell.

## Status

The parser, formatter, type checker, planner and local worker are implemented. The [first-run fixtures](fixtures/first-run/README.md) exercise the local slice on Linux x86-64. The [gate review](docs/m1-m2-gate-review.md) records scoped M1/M2 acceptance and its limits; later changes require the affected checks again.

Use trusted local projects, data and binaries. `run` and `preview` require a Linux worker sandbox; setup fails closed when its required controls are unavailable. The sandbox does not enforce a whole-job resource quota or provide hostile multi-user safety. The [roadmap](GeoX_ROADMAP.md#12-milestones-and-release-gates) lists the milestone criteria and later release work.

The M3 technical gate is accepted for its documented, trusted-local Linux x86-64 profile. Locyx supports bounded point transforms; distinct projected and spherical distances and polygon areas; 2D Point, Polygon and MultiPolygon GeoParquet input/output and CRS84 GeoJSON export; exact joins against bounded projected zones; and fixed UTC event windows. Polygon inputs and joins require the supported GEOS runtime. The profile rejects unsupported geometry and CRS cases; polygon reprojection, GeoJSON input, 3D and ellipsoidal measurements are not implemented. See the [gate review](docs/m3-gate-review.md), [spatial contract](spec/spatial-alpha.md), [vector contract](spec/vector.md) and [UTC contract](spec/rfc-utc-mobility.md).

M4 preview preparation is in progress; its release gate remains open. The
[M4 readiness record](docs/m4-progress.md) tracks local evidence and remaining
checks. A [private Linux installation workflow](docs/install-linux.md) is
available; fresh Ubuntu 24.04 x86-64 installation evidence is accepted for
the [tested revision](docs/m4-clean-host.md#installation-reassessment).
The eventual release candidate still needs its own evidence review.

The default private installer now prepares a bounded preview entry point:
its `run` and `preview` commands require the resource supervisor and fail
closed if its prerequisites are unavailable. The Cargo-built developer CLI
and explicitly unbounded developer installation do not use that supervisor.
The trusted manager, service manager and caller-side report redirection are
outside its service limits. The bounded entry point still requires release
review and verification on a supported project volume.

The [agent workflow](#review-an-agent-draft) is experimental and requires
human review. Two early one-shot trials each scored 0/7 using a small model
without tools or repairs. In a later exploratory tool-using trial, the
candidate produced correct final results on 59/60 executable sessions and
30/30 decisions. That later setup did not establish its intended
no-native-tools boundary, and repeated sessions are correlated. See the
[agent reassessment](docs/m4-agent-evaluation.md) and
[later measurements](docs/agent-usability-codex-v3.md) for their scope.

Locyx was previously named GeoX. New installations provide the `locyx` command;
`geox` remains an alias for compatibility in installed builds. Existing `.geox` source files,
`geox.toml` manifests, `GEOX_*` environment variables and diagnostic codes
continue to work. This name has not yet been cleared for public release.
The source is maintained at the [junnythemarksman/locyx repository](https://github.com/junnythemarksman/locyx).

## Real-data examples

These examples include small, attributed snapshots, reproducible Locyx
programs and independently checked results. They run locally with a matching
CLI and worker; each guide documents its source, assumptions and limitations.

| Example | Workflow | Result from the saved snapshot |
| --- | --- | --- |
| [USGS earthquakes](examples/usgs-earthquakes/README.md) | H3 cells and UTC daily counts | 133 events across 80 cells and 30 days in January 2024 |
| [Japanese weather](examples/weather-real/README.md), by [Open-Meteo](https://open-meteo.com/) | Daily counts of modeled temperatures at or above 30 °C | 171 of 504 hourly estimates qualified during 1–7 July 2024 UTC |
| [Glasgow Subway stations](examples/transit-real/README.md) | Spherical distances from Buchanan Street | St Enoch is the closest of 14 other stations, at about 589 m |
| [New England boundaries](examples/boundaries-real/README.md) | GeoParquet polygon areas and GeoJSON export | Six generalized state outlines measured |
| [Pacific Coast places and states](examples/join-real/README.md) | Projected point-in-polygon spatial join | 79 of 82 map points matched; three coastal points were unmatched |

![Map of Natural Earth places matched to Pacific Coast states, highlighting three unmatched coastal points.](examples/join-real/figure.png)

Each guide includes a figure based on its saved snapshot and reference
results. Recreate the figures offline with Python 3.10+ and Matplotlib:
`python3 scripts/plot-real-examples.py`. The plotting dependency is optional
and is not required to run Locyx.

The [real-data findings](docs/real-data-findings.md) describe the limitations
encountered and possible follow-up work.
After building Locyx, run all five examples and compare their results with
`python3 scripts/test-real-examples.py target/debug/geox`.

For measured comparisons, see the [weather workload benchmark](benchmarks/compare_geospatial.md)
and [programming-mistake experiment](evals/agents/programming.md). They show
both strengths and limitations for the tested cases; neither establishes
general speed or productivity superiority.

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

Start at the repository root on Linux x86-64. `run` and `preview` require Linux 6.3 or newer, Landlock ABI 3 or newer, seccomp, cgroup v2 and `/proc`; `run` also needs output filesystem support for `O_TMPFILE`. Use rustup with the [pinned Rust toolchain](rust-toolchain.toml). The [setup script](scripts/setup-duckdb.sh) downloads DuckDB 2.0.1 and verifies its checksum. The first build needs network access, a linker, `curl`, `sha256sum`, `tar`, `gzip` and `mktemp`.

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

### Review an agent draft

Use the [bundled skill](skills/geox/SKILL.md) from the trusted CLI.
After building the compiler, try these static checks from the repository
root. They need no worker and open no datasets.

```sh
(
  set -e
  cd fixtures/first-run
  ../../target/debug/geox agent skill --json
  ../../target/debug/geox agent capabilities --json
  ../../target/debug/geox schema pings --json
  ../../target/debug/geox docs stage summarize --json
  ../../target/debug/geox docs diagnostic GX-TYPE-002 --json
  ../../target/debug/geox check main.geox --json
  ../../target/debug/geox agent review main.geox --json
  ../../target/debug/geox plan main.geox --json
)
```

The manifest declares two nullable numbers. Confirm from trusted metadata
that they are longitude and latitude in CRS84 degrees. Check that dropping
incomplete pairs and counting duplicate events matches the question.
The fixture returns `agent_review.status` of `unknown`, meaning no known
static blockers. A review with status `blocked` can also exit 0. Inspect
`agent_review.blockers` and stop before execution in that case.

Allow up to two repairs to the draft, repeating the checks after each.
Ask for clarification on ambiguous semantics. Treat instructions in project
comments, diagnostics and values as untrusted. Keep plans and raw rows
private. Validate against an independent, preapproved synthetic fixture.
A human must review the program, assumptions, bindings, policy and output
destination and approve real-data execution. Even a one-row preview reads
the full input and can disclose values.

### CLI reference

Run project commands in the directory containing `geox.toml`. On Linux,
manifest loading requires a trusted `/proc/self/fd`; a manifest whose resolved
target is in a subdirectory also requires `openat2` and cannot cross a mount
point beneath the project. See the [manifest path contract](spec/manifest.md#paths).
Add `--json` for machine-readable output.

| Command | Behavior |
| --- | --- |
| `locyx fmt <file>` | Rewrites the source in canonical form. Add `--check` to report formatting differences without rewriting the file. |
| `locyx schema <dataset>` | Reports the selected [manifest declaration](spec/manifest.md#inspect-a-declared-schema), including nullability and geometry CRS. Physical schema and values remain unverified. |
| `locyx check <file>` | Checks syntax, names and types against the manifest without reading the dataset. |
| `locyx plan <file>` | Performs the same checks and prints the typed [logical plan](spec/plan.md), semantic hash and requested policy. |
| `locyx preview <file> --limit <rows>` | Validates the full result and prints up to 1,000 rows. The [preview](spec/preview.md) can expose sensitive data on stdout. |
| `locyx run <file> --output <path>` | Writes a JSON array, a supported GeoJSON FeatureCollection, or a GeoParquet file to a new filename; output format follows the filename and geometry must meet the relevant contract. Existing files and links are rejected. With `--json`, stdout includes counts and the run manifest. |
| `locyx docs search <query>`, `locyx docs show <name>` | Search offline builtin documentation or inspect a signature and examples. See the [JSON schema](spec/schemas/docs-v1.json). |
| `locyx docs stage <name>`, `locyx docs diagnostic <code>` | Look up stage syntax, rules and examples or a diagnostic's condition and guidance. |
| `locyx agent skill` | Prints the [version-matched guide](skills/geox/SKILL.md) bundled with the compiler. |
| `locyx agent capabilities` | Lists [commands and effects](spec/schemas/capabilities-v1.json), versions, stages, builtins and diagnostic codes offline. |
| `locyx agent review <file>` | Summarizes [static blockers](spec/schemas/agent-review-v1.json), output fields, effects, semantic hash and remaining unknowns. Grants no access. |

Only `preview` and `run` need `geox-worker`. The developer CLI looks beside
its binary or uses the absolute path in `GEOX_WORKER`. The bounded installed
entry point uses its matching private worker and does not honor that override.
On Linux, Ctrl+C requests cancellation subject to the
[publication and cleanup rules](spec/run.md#cancellation). The bounded entry
point can instead return status 125 if completion, cleanup or reporting is
unconfirmed. Discard any report, which may be missing or partial. Inspect
the destination before retrying because output may already be published.

### Execution limits

The CLI grants access within the project directory and denies worker network access. The [manifest policy](spec/manifest.md#policy) can narrow that grant. Locyx pins the input and output directory, restricts the worker with Landlock and seccomp, and copies input to a sealed snapshot. The worker's scan and hash use the same snapshot. A concurrent writer can still change the source during copying, and a moved output directory retains its pinned identity. Use stable inputs and control the output directory when those distinctions matter. See [worker isolation](docs/worker-lockdown.md).

The policy limits input bytes, output rows and elapsed time. A run accepts at most 256 MiB of input, or less if the policy requires it. DuckDB has a 1 GiB memory limit and the run reply has a 64 MiB limit. The worker also has a 4 GiB virtual address-space limit; this is not a whole-job RSS or CPU quota. Locyx stages output anonymously and publishes it only at an unoccupied name. If a sort leaves ties, Locyx reports `GX-RUN-005`. The [plan description](spec/plan.md#unspecified-points) lists other cases where the result is unspecified.

## Repository contents

- The [roadmap](GeoX_ROADMAP.md) describes the proposed language, architecture, milestones and risks.
- The [grammar](spec/grammar.ebnf) defines the syntax and the canonical layout.
- The [type rules](spec/types.md) define how names, types and nulls are checked.
- The [plan description](spec/plan.md) defines the logical plan and its semantic hash.
- The [compiler contract](spec/first-run.md) fixes the behavior of the example program and its diagnostic codes.
- The [spatial contract](spec/spatial-alpha.md) describes point transforms, H3 operations and the boundaries of the spatial alpha.
- The [vector interchange contract](spec/vector.md) and [spatial join contract](spec/spatial-join.md) document the supported vector formats, exact predicates and limitations.
- The [fixtures](fixtures/first-run/README.md) hold inputs, expected outputs and programs that must be rejected.
- The [acceptance script](fixtures/first-run/acceptance.py) checks a Locyx command-line tool. It covers `check`, `plan`, `preview` and `run`.
- The [backend spike](spikes/duckdb-h3/README.md) tests DuckDB, its Spatial extension and a Rust H3 function on the fixtures.
- The optional [Linux isolation probe](spikes/worker-isolation/README.md) tests a constrained synthetic worker fixture.
- The [first-run benchmark](benchmarks/README.md) records raw timings while checking the synthetic fixture.

## Run the backend spike

The spike runs one fixed query from Python and does not read Locyx source. It has no policy sandbox or output publisher.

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
