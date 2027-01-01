# First-run benchmark (GX-020)

For broader evidence, see the [weather scaling benchmark](weather.md), the
[three-way runtime comparison](compare_geospatial.md), and the
[paired programming-mistake experiment](../evals/agents/programming.md).
The [H3 cache experiment](h3-cache.md) compares the optimized worker with
an otherwise identical build on repeated and distinct coordinates.
In that selected set, GeoX caught a missing coordinate projection during
static checking, while the tested Python program returned incorrect counts.
Both implementations also returned incorrect results for other edits. This
is evidence about particular checks, not a productivity or superiority claim.

This measures one verified workflow on the [three-row synthetic CSV](../fixtures/first-run/README.md).
The five default samples are raw observations. They establish no p95, speed
comparison or performance claim.

A [local five-sample report](results/first-run-local.json) records one verified
run on the machine described in that report. It used worker protocol 4,
before the mandatory sandbox and sealed-snapshot changes. It is not a
measurement of the current execution path. Other machines and workloads can
produce different results.

## Run offline

Start at the repository root on Linux x86-64 with Python 3.12, the pinned Rust
toolchain, cached dependencies and [DuckDB 2.0.1 already installed](../worker/README.md#build-and-test-on-linux-x86-64).
If both binaries are already built from this checkout, skip the first two lines.

```sh
export GEOX_DUCKDB_LIB_DIR="$HOME/.cache/geox-deps/v2.0.1"
cargo build --locked --offline --workspace
python3 -B benchmarks/first_run.py target/debug/geox --samples 5
python3 -B benchmarks/test_first_run.py target/debug/geox
```

The harness uses the Python standard library. It selects the worker beside
the resolved CLI, overriding `GEOX_WORKER` for child processes. Use trusted
binaries. Each sample uses a new temporary directory, with no caches flushed
and no unreported warmup. The benchmark does not install dependencies or
enforce network isolation.

## What a sample checks

1. Read the CLI version and embedded skill. Match the skill to this checkout,
   find H3 using `docs search` and recover the program from `docs show count`.
   It must match both the guide and the checked-in source.
2. Check canonical formatting, types and the ordered plan before copying the
   input into the project. The plan must grant no access.
3. Preview and run the program. Both must match the expected H3 record and
   reconcile 3 input, 1 filtered, 0 invalid, 2 processed, 1 group and 1 output.
   The [acceptance runner](../fixtures/first-run/acceptance.py) also supplies
   checks for the plan, file digests, schema, policy and backend versions.
   Every sample must match the first one's versions, plan hash and output hash.

## Reading the report

The command writes one JSON object to stdout. Redirect it to a fresh file to
keep the raw measurements. Compare reports only with their build and machine
context. The host fields omit hostnames. The hashes identify both executables,
the dependency lock, benchmark and acceptance scripts, guide and fixture files.
The report excludes source text, input rows, results, paths and CLI logs.

Each `samples` entry has a one-based index. `wall_ns` measures each command
from invocation through process exit and output capture using a monotonic
clock. `total_ns` also includes project creation, copying, JSON decoding,
verification and cleanup. It excludes the initial executable and fixture
hashing, installation and compilation. `run_elapsed_ms` comes from the
[run manifest](../spec/run.md) and includes checking through publication.
These timings overlap. Input and output sizes refer to file lengths.

Exit 0 means every requested sample passed. Exit 1 records a setup failure
or stops at the first failed sample with its stage, reason and available
timings. Each CLI process has a 30-second timeout. The report distinguishes
`passed`, `failed` and `unattempted` samples. Invalid arguments exit 2 before
measurement. The test script checks source preservation, failure accounting,
redaction and rejection of altered discovery, counts, records and digests.
