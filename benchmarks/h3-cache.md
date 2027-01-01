# Reusing H3 cells within a DuckDB chunk

The [local measurements](h3-cache-local.json) compare two GeoX release
builds that shared the same CLI. The worker gained a 64-slot direct-mapped
cache in `geox_h3`. Each slot holds one successful result, keyed by both
exact Float64 bit patterns and the full resolution. Distinct inputs that
hash to one slot can evict each other. They cannot reuse each other's
result. Each new input chunk starts empty. NULL arguments still produce
NULL, and each miss calls the existing checked h3o conversion.

## What changed on this machine

Each row summarizes eight pairs of fresh `geox run` processes. Times
include the CLI, input snapshot, worker, query and JSON publication.
Ratios divide uncached time by cached time. The last column takes that
ratio within each adjacent pair before taking the median.

| Input | Rows | Median uncached ms | Median cached ms | Ratio of medians | Median paired ratio |
| --- | ---: | ---: | ---: | ---: | ---: |
| Three repeated locations | 1,000,000 | 3978.6 | 532.3 | 7.475 | 7.522 |
| Distinct coordinates | 1,000,000 | 4277.1 | 3996.7 | 1.070 | 1.003 |
| Repeated weather observations | 1,008,000 | 2288.6 | 1121.1 | 2.041 | 2.052 |
| Three repeated locations | 250,000 | 1076.5 | 213.3 | 5.047 | 5.029 |
| Distinct coordinates | 250,000 | 1078.3 | 1070.2 | 1.008 | 1.004 |

The repeated cases saved time on this host. **The distinct-coordinate
results are inconclusive.** The million-row paired ratio is close to
one despite a 7% difference between separate medians. Timing varied
substantially between pairs. Cache lookup and replacement add work on
misses. The grid has many different coordinates but only 13 output cells
at one million rows. It says little about large aggregations, intermediate
repeat rates, frequent collisions, other resolutions or other machines.

## Inputs and checks

Both synthetic cases adapt the [first-run program](../fixtures/first-run/main.geox)
to resolution 4 with a 64 MiB input limit. CSV coordinates have three decimal
places. Python's `random.Random(42).choice` picks among three weather grid
centers for each repeated row. Distinct points use longitude
`139 + (i % 1000) / 1000` and latitude `35 + (i // 1000) / 1000`, starting
at zero. The shorter tests use the first 250,000 rows. H3 C 4.1.0 supplied
the synthetic cell IDs for an independent count by cell. The
[weather case](weather.md) used 2,000 shuffled copies, 342,000 qualifying
samples, and the existing independent weather reference with H3 C cells.

Weather data by [Open-Meteo](https://open-meteo.com/) under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). The workload repeats
and shuffles modified [ERA5 data](../examples/weather-real/README.md#source-and-preparation)
from the Copernicus Climate Change Service for 2024. Neither the European
Commission nor ECMWF is responsible for how these data are used.

All 80 measured runs matched every reference group and all six counts.
The input, semantic plan and output hashes agreed across builds for
every case. Both builds also rejected each of five bad rows after 8,195
valid repetitions with exit 5, GX-DATA-001 and no output file. These
checks cover the sampled inputs. H3 indexing still uses h3o's numeric
implementation on misses.

## Measurement conditions

The [raw report](h3-cache-local.json) includes hashes of both pairs of
executables, the local libraries and the shared modified release sources.
The source was a frozen working copy based on `a264201` with IR 5 and
Float64 comparison changes, before later ordering changes. Only
`worker/src/functions.rs` differed between the measured release builds.
Formatting the test module declaration and rebuilding gave the same
worker hash. Both builds used Rust 1.95.0, DuckDB 2.0.1 and h3o 0.12.0.

On Linux under WSL2 with a Core i5-13600KF, `taskset -c 6` pinned the
large series and `taskset -c 10` pinned the short series. Two local Python
drivers shared [the timing helper](weather.py). The report combines their
raw samples. Other work ran on this host and the series partly overlapped.
RSS from Linux wait4 can include memory inherited before exec.

Each case started with one excluded warm-up pair, cached then uncached.
The large series ran in table order, alternating uncached-first and
cached-first pairs. The short series reversed workload order on even
pairs, switching which build ran first every two pairs. Data generation,
reference computation and verification ran outside the timer.

## Repeat the comparison offline

Use trusted local binaries and libraries, cached dependencies and the
[Linux build setup](weather.md#reproduce-offline). Set `H3_LIB` to the
absolute path to H3 C 4.1.0 and `GEOX_DUCKDB_LIB_DIR` to the directory
containing DuckDB 2.0.1. The harness hashes the supplied libraries. Ensure
the worker links the specified DuckDB library. The commands below repeat
the experiment on the current source by switching only the worker file
in a temporary copy. Later source changes can change the results and
binary hashes. Verify the file still differs from the old version only
by this optimization before using it for a comparison.

```sh
set -eu
git diff a264201 -- worker/src/functions.rs
work=$(mktemp -d)
mkdir "$work/src" "$work/before" "$work/after"
cp -R Cargo.toml Cargo.lock rust-toolchain.toml src skills worker fixtures "$work/src/"
git show a264201:worker/src/functions.rs > "$work/src/worker/src/functions.rs"
for arm in before after
do
  if [ "$arm" = after ]; then
    cp worker/src/functions.rs "$work/src/worker/src/functions.rs"
  fi
  (cd "$work/src" && cargo build --offline --locked --release --workspace --target-dir "$work/target")
  cp "$work/target/release/geox" "$work/target/release/geox-worker" "$work/$arm/"
done
python3 -B benchmarks/h3-cache.py "$work/before/geox" "$work/after/geox" \
  "$H3_LIB" "$GEOX_DUCKDB_LIB_DIR/libduckdb.so" --cpu 6 --control-cpu 10
```

The [reproduction script](h3-cache.py) runs both series sequentially.
Choose available logical CPUs or omit the affinity options to use the
first available one. Use `--samples 1` for a smoke test. The maximum and
default are eight pairs per case. Every CLI call has a 30-second timeout.
The script emits JSON to stdout and stops with a nonzero exit on a failed
check. The build copy and binaries remain under `$work`.
