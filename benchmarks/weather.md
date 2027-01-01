# Weather workload at three input sizes

This benchmark measures one complete `geox run` command on **repeated
records** from the [weather example](../examples/weather-real/README.md).
Every run uses the same 504 hourly estimates at three grid centers in
Japan. The larger files add no new weather observations. All sizes have
the same 15 occupied UTC day and H3 cell groups.

Weather data by [Open-Meteo](https://open-meteo.com/) under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). This workload
reorders and repeats modified Copernicus Climate Change Service information
for 2024. Neither the European Commission nor ECMWF is responsible for how
the Copernicus information or data in this benchmark are used. See the
[attribution and preparation details](../examples/weather-real/README.md#source-and-preparation).

## Reproduce offline

Use Linux x86-64 with Python 3.12, the pinned Rust toolchain, cached crates
and [DuckDB 2.0.1](../worker/README.md#build-and-test-on-linux-x86-64).
The harness needs Python's standard library and the usual
[worker isolation support](../docs/worker-lockdown.md).

```sh
export GEOX_DUCKDB_LIB_DIR="$HOME/.cache/geox-deps/v2.0.1"
cargo build --locked --offline --workspace --release
python3 -B benchmarks/test_weather.py target/release/geox
python3 -B benchmarks/weather.py target/release/geox
```

The default is three samples at each size, smallest first. For a quick check
append `--copies 2 --samples 1` to the final command. The CLI accepts 2, 200
or 2,000 copies and 1 to 50 samples per size. Supply a trusted CLI with the
matching worker beside it. The temporary projects and outputs are removed
after each sample. The harness prints one JSON report. Exit 0 means every
sample passed. Exit 1 records the first failure, counting all remaining
samples as unattempted. Invalid arguments exit 2.

## Workload and checks

The harness pins the original JSON response and the prepared CSV by SHA-256.
For each sample, it starts Python's `random.Random(42)`, writes one CSV header
and repeatedly shuffles the same 504 data lines in place, appending a whole
block after each shuffle. The result contains exactly the original bytes
of each data line with the specified multiplicity. Generation is capped at
2,000 copies and 64 MiB. Only the temporary manifest changes its input cap,
to the exact generated file length. It retains the 1,000-row output cap,
network denial and 10,000 ms worker deadline.

The [program](../examples/weather-real/main.geox) keeps integer temperatures
of at least 300 tenths of a degree Celsius, groups by midnight UTC and
resolution-4 H3 cell, counts and sorts by both keys. Python independently
compares the original decimal Celsius values to 30, extracts UTC dates and
uses the [three documented H3 C 4.1.0 cell IDs](../examples/weather-real/README.md)
for the exact grid coordinates. These are fixed reference IDs. The harness
does not load H3 C. It multiplies each reference count by the number of
copies and checks every ordered JSON record, including integer types.
It checks both sets of run counts, policy, source, plan, sealed input and
published output hashes, byte lengths and consistency across samples.
The largest case filters out 666,000 rows and processes 342,000.

For comparisons, [weather.py](weather.py) exposes `generate(project, copies)`
for an empty temporary directory, `expected(reference(), copies)` for the
ordered records and counts, and `measure(argv, project, sample, env)` for
timing a fresh process. Compare only verified outputs from identical
input hashes. Describe differences in validation, isolation and publication.

## Local observations

[Raw report](results/weather-local.json) from a release build at
`a264201f6a3a99164a343cef5e4ca8225c29d51c` with Rust 1.95.0. Linux reported
an Intel Core i5-13600KF, 20 logical CPUs and 56,555,312 KiB of memory.
DuckDB uses one thread and disables disk spill. This was a shared host
without cache control or performance isolation. All nine samples passed.

| Input rows | CSV bytes | Wall seconds for three runs | Largest process RSS in KiB, same order |
|---:|---:|---|---|
| 1,008 | 44,066 | 0.113, 0.115, 0.106 | 62,952, 63,048, 63,004 |
| 100,800 | 4,401,650 | 0.326, 0.342, 0.321 | 67,692, 67,572, 67,472 |
| 1,008,000 | 44,016,050 | 2.339, 2.281, 2.313 | 144,728, 145,320, 145,444 |

- `wall_ns` spans process launch through exit, including static checks,
  worker startup, snapshotting, validation, calculation and publication.
  It excludes building, generating and hashing the test data, the separate
  plan command, decoding and verification. Each sample uses fresh processes.
  Data generation and hashing can warm the filesystem cache. Earlier trials
  and tests also ran on this host. No cold-cache timings are claimed.
- `elapsed_ms` is the [run manifest](../spec/run.md) timer through
  publication. It overlaps wall time. The worker deadline covers the
  worker exchange. The harness separately allows 30 seconds after spawning
  the command before killing its process group. A worker timeout is
  reported as `worker_timeout` and a harness timeout as `command_timeout`.
- Linux `wait4` for this invocation supplies user and system CPU seconds
  and `ru_maxrss`, recorded as `max_process_rss_kib`. This includes the
  largest individual peak of the CLI and children it waited for, including
  its worker. The test checks this using a wrapper and a child allocating
  32 MiB. The peak can include the launcher's memory before `exec`, so it
  is an upper bound on the largest individual peak after launch. This
  particularly affects [small processes](compare_geospatial.md#local-observations).
  Concurrent total memory, page cache, snapshot storage and cgroup peaks
  are unmeasured. DuckDB's 1 GiB setting is a separate engine limit.

These measurements cover one low-cardinality filter and aggregation.
They cannot establish tail latency, performance on diverse coordinates,
or a speed advantage over another tool. A follow-up experiment could
measure whether reusing the output count for a single final aggregation
with only a subsequent sort saves work. The worker currently runs a
separate group-count query. A later filter or second aggregation can
change the output count and would need separate treatment.
