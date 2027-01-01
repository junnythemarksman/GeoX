# Counting hot weather samples by UTC day and H3 cell

Two local comparisons cover one task with
three grid centers and 15 output groups. Increasing input size repeats
the same 504 observations in shuffled blocks. It increases work per group
without increasing spatial coverage. See [weather.md](weather.md) for
generation, the reference calculation and the data credits.

## IR v5 with the H3 cache

The [cached run](results/compare_geospatial-cached-local.json) passed all
54 timed invocations and 12 controls. Each engine produced the same output
hash and counts as in its earlier run on the same input bytes.

![Wall-time comparison of the cached GeoX build, Python with H3 C, and DuckDB with Python across three repeated-weather input sizes.](results/compare-geospatial-cached.png)

Regenerate the figure with optional Matplotlib:
`python3 benchmarks/plot_comparison.py --input benchmarks/results/compare_geospatial-cached-local.json --output benchmarks/results/compare-geospatial-cached.png --optimized`.

| Input rows | Implementation | Median wall ms (range) | Median CPU ms | Median max RSS MiB | Rows/s at median time |
|---:|---|---:|---:|---:|---:|
| 1,008 | GeoX | 116.1 (114.1–122.7) | 114.7 | 61.6 | 8,683 |
| 1,008 | Python | 41.7 (40.7–49.6) | 42.4 | 20.4 | 24,195 |
| 1,008 | DuckDB + Python | 115.3 (112.5–119.6) | 127.8 | 69.0 | 8,746 |
| 100,800 | GeoX | 213.1 (208.9–227.3) | 213.5 | 66.1 | 473,000 |
| 100,800 | Python | 326.9 (324.3–336.2) | 334.6 | 20.4 | 308,371 |
| 100,800 | DuckDB + Python | 197.7 (191.6–202.2) | 212.1 | 72.9 | 509,927 |
| 1,008,000 | GeoX | 1,116.4 (1,099.4–1,122.4) | 1,130.2 | 142.1 | 902,892 |
| 1,008,000 | Python | 2,953.4 (2,932.2–2,972.6) | 3,008.4 | 20.4 | 341,299 |
| 1,008,000 | DuckDB + Python | 909.2 (898.0–916.8) | 955.6 | 111.1 | 1,108,671 |

Streaming Python had the lowest median wall time at 1,008 rows. GeoX and
the hybrid query had overlapping ranges there. At both larger sizes,
DuckDB + Python had the lowest median, followed by GeoX. At 1,008,000
rows GeoX took about 62% less time than streaming Python and 23% more
than the hybrid query. Only GeoX included worker isolation, a sealed
snapshot and provenance checks. The three repeated locations favor
caching and pre-aggregation. Six runs per combination on these data
cannot predict performance on diverse coordinates or other workloads.

The CLI and worker hashes match the cached build in the
[controlled cache experiment](h3-cache.md#measurement-conditions).
This was a frozen Rust 1.95.0 release build from a working copy based
on `a264201`, with IR v5 and Float64 comparison changes, before later
ordering changes. A build from today's checkout may differ. The rerun
used the same comparison scripts and libraries on the same shared WSL2
host, without CPU pinning. The reference helper `test-real-examples.py`
changed between studies. The two three-way runs were collected separately,
so use the paired cache experiment to estimate the effect of caching.
Python's reported RSS was 20,916 KiB throughout this rerun and includes
the launcher limitation described below.

## Earlier IR v4 baseline

The [original measurements](results/compare_geospatial-local.json) and
chart below use IR v4, before the H3 cache.

![Three-panel comparison of GeoX, Python with H3 C, and DuckDB with Python for 1,008, 100,800, and 1,008,000 repeated weather rows.](results/compare-geospatial.png)

The chart uses the raw wall times: bars show the median and whiskers show
the observed range. It can be regenerated with optional Matplotlib using
`python3 benchmarks/plot_comparison.py`. The baselines have different
isolation and publication guarantees, as described below.

All 54 timed invocations and 12 untimed controls passed. Python had the
lowest median wall time at 1,008 rows and the lowest reported peak RSS
at every size. DuckDB + Python was fastest at both larger sizes.
At 1,008,000 rows GeoX took about 25% less wall time than streaming Python
and 2.5 times as long as the hybrid query. At 100,800 rows the GeoX and
streaming Python ranges overlap. Six observations per combination do not
support p95 estimates or claims about small differences.

| Input rows | Implementation | Median wall ms (range) | Median CPU ms | Median max RSS MiB | Rows/s at median time |
|---:|---|---:|---:|---:|---:|
| 1,008 | GeoX | 121.6 (112.2–138.3) | 120.1 | 61.6 | 8,288 |
| 1,008 | Python | 43.8 (41.7–55.6) | 44.2 | 20.4 | 23,038 |
| 1,008 | DuckDB + Python | 118.4 (113.2–120.4) | 131.5 | 68.5 | 8,511 |
| 100,800 | GeoX | 335.3 (330.5–336.8) | 332.2 | 66.2 | 300,589 |
| 100,800 | Python | 328.1 (325.5–333.9) | 334.0 | 20.4 | 307,252 |
| 100,800 | DuckDB + Python | 195.8 (190.0–202.7) | 209.0 | 72.9 | 514,878 |
| 1,008,000 | GeoX | 2,275.3 (2,258.5–2,290.5) | 2,312.8 | 142.2 | 443,024 |
| 1,008,000 | Python | 3,019.5 (2,939.3–3,028.3) | 3,076.5 | 20.4 | 333,834 |
| 1,008,000 | DuckDB + Python | 908.1 (900.1–930.4) | 936.4 | 111.0 | 1,110,003 |

The Python RSS figure is an **upper bound** on the peak after program
launch. Linux `wait4` can include the launcher's memory before `exec`.
All 18 Python runs reported exactly 20,896 KiB. A separate check with
`/bin/true` also reflected the launcher's footprint, which rose when
the harness allocated extra memory before starting the command.

The validation work matters. In an exploratory run relying on the native
float parsers, Python finished the largest case ahead of GeoX. Those parsers
can admit overflowing numeric literals as infinity on rows later filtered
out. The reported runs include decimal syntax and overflow checks on
both coordinates before filtering and a control for this case. The pilot
used different validation and is excluded from the table.

## Reproduce offline

Use the [weather build instructions](weather.md#reproduce-offline) and a
trusted local H3 C 4.1.0 shared library. Use the same DuckDB 2.0.1 library
as the worker. From the repository root, set H3_LIB to the absolute path
of libh3.so and run the following on Linux with Python 3.12.

```sh
python3 -B benchmarks/compare_geospatial.py target/release/geox \
  "$H3_LIB" "$GEOX_DUCKDB_LIB_DIR/libduckdb.so" --samples 6
```

Use only trusted inputs and binaries. The harness verifies the saved CSV
and source JSON digests and records library hashes. It checks the DuckDB
version at runtime. The H3 version comes from the local build header.
Exit 0 requires every control and sample to pass. Exit 1 stops the study
on the first failed check and reports unattempted timings. Exit 2 indicates
invalid arguments.

## What the three processes do

All read the same CSV bytes, validate fields, keep samples at or above 300
tenths of a degree Celsius, compute midnight UTC and H3 resolution 4,
count duplicates and write ordered JSON. The harness checks every row and
all six counts against the [independent reference](weather.py), including
342,000 qualifying samples at the largest size. It compares parsed outputs
because JSON formatting can differ.

* **GeoX** runs the [six-line program](../examples/weather-real/main.geox)
  with the compiler, worker, DuckDB and h3o. It constructs the point and
  cell before aggregation. The harness also verifies plan, policy, hashes
  and byte lengths.
* **Python** streams through the standard CSV reader, validates each row,
  uses a Counter and calls H3 C via ctypes with a 4,096-entry cache.
* **DuckDB + Python** uses a fixed [SQL query](compare_geospatial_baselines.py)
  to validate and group by UTC date and exact coordinates. It writes a
  small intermediate CSV including one extra group for filtered rows.
  Python maps coordinates to cells using the same cache and sums partial
  counts, so even different coordinates in one cell would contribute to
  the same group.

Both baselines have only three H3 cache misses per run. For this workload,
pre-aggregation and caching are legitimate optimizations. These timings
cannot isolate H3 kernel speed, predict performance for unique coordinates
or establish general language performance. The SQL path includes Python
startup and intermediate I/O. It is a hybrid implementation.

Each engine also runs four untimed controls on altered copies of the
504-row CSV. A hot row with longitude 999 must fail. The same range error
on a cold row must leave the correct output unchanged. A malformed
calendar date or overflowing coordinate literal on a cold row must fail
before publication. For failures the harness checks exit 5 and an empty
output directory. It checks specific GeoX codes and broader baseline
categories. The SQL baseline groups query errors with input errors.
The controls exercise selected semantics. They do not establish parser
equivalence for arbitrary CSV, multiple simultaneous errors or all null
and quoting cases.

Only GeoX enforces worker isolation, a sealed input snapshot, policy
limits, provenance reporting and pinned-directory publication. The
baselines trust the private project and use exclusive file creation.
They provide no equivalent OS sandbox, policy enforcement, snapshot,
publication protocol or provenance checks. The comparison measures
elapsed time to the same checked records under these different guarantees.
It cannot establish programming productivity or agent correctness.

## Measurement boundary

Each size runs all six engine orders, once each, in permutation order.
Every command starts in a new temporary project. Timing covers process
launch through exit including imports, parsing, query work and file output.
It excludes build, installation, input generation and hashing, the separate
GeoX plan check, verification and cleanup. The controls precede all timed
runs. Input writes and hashing warm the page cache. No cache flushes or
CPU isolation were used. This is fresh-process timing with warm files.
The common parent timeout is 30 seconds. GeoX also imposes a 10-second
worker deadline. Both DuckDB queries use one thread, a 1 GiB memory
setting and no disk spill. Python streams on one thread.

The IR v4 release build used GeoX revision
`a264201f6a3a99164a343cef5e4ca8225c29d51c` and Rust 1.95.0 on a shared
Linux x86-64 host with a Core i5-13600KF, 20 logical CPUs and 56,555,312
KiB RAM. The report includes software versions, input and binary digests,
raw wall and CPU measurements and Linux `wait4` maximum process RSS.
The raw field `max_process_rss_kib` includes the largest individual
peak across the invocation and children it waited for, including any
peak before `exec`. Concurrent total memory was unmeasured. File sizes
are logical lengths. Physical disk traffic and cache hits were not measured.

Weather data by [Open-Meteo](https://open-meteo.com/) under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The benchmark
repeats and shuffles modified Copernicus Climate Change Service information
for 2024. Neither the European Commission nor ECMWF is responsible for how
the Copernicus information or data are used.
