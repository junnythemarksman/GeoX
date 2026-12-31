# DuckDB, Spatial and H3 capability spike

This experiment runs one fixed query over the [first-run fixtures](../../fixtures/first-run/README.md).
Python embeds DuckDB and registers a Rust `h3o` function at resolution 2.
Spatial constructs a point as `ST_Point(lon, lat)`. The function receives
`ST_Y(point)` first, then `ST_X(point)`. DuckDB groups and sorts the cells.
The probe reads only the synthetic fixtures. It has no GeoX compiler, policy
sandbox or output publisher.

## Reproduce on Linux x86-64

Start in `spikes/duckdb-h3`. For a fresh environment, the following one-time
bootstrap requires network access, Python 3.12 with venv, Cargo and a linker.
Use the Python binding for extension installation so the ABI matches.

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

The probe disables automatic extension installation and loading. It checks the
embedded engine build, platform, Spatial revision, Parquet loading and axis
order before opening any fixture. A missing dependency or mismatch exits
nonzero. A new Spatial build in the extension repository may differ from
the tested revision. Preserve the matching signed extension for repeat runs.

## Tested configuration

Ubuntu 24.04.5 LTS under WSL2, x86-64, CPython 3.12.3 and Rust/Cargo 1.95.0.
The offline run used an existing cache. Fresh online bootstrap and macOS
remain untested.

| Component | Observed version | Project license |
| --- | --- | --- |
| DuckDB Python + engine | 1.4.3, `d1dc88f950`, `linux_amd64` | MIT |
| [DuckDB Spatial](https://github.com/duckdb/duckdb-spatial) | `2f2668d` for DuckDB 1.4.3 | MIT |
| NumPy for Python UDF registration | 1.26.4 | BSD-3-Clause |
| h3o, h3o-bit | 0.7.1, 0.1.2 | BSD-3-Clause |
| either, float_eq | 1.19.0, 1.0.1 | MIT or Apache-2.0 |
| libm | 0.2.16 | MIT |

The tested `spatial.duckdb_extension` SHA-256 was
`bd3077ba46c524a0440c810ae4067cee29e82ce4d95f40c44cfee1a5087d4afe`.
Review bundled third-party notices before redistributing native binaries.

## Results

- CSV, reversed CSV columns and Parquet each produced one group with two
  events after filtering one null. The cell matched the
  [official H3 example](https://h3geo.org/docs/api/indexing/#latlngtocell)
  at latitude 45°, longitude 40° (`822d57fffffffff`). Swapping axes gave
  `822c07fffffffff`.
- The multi-cell input produced one event in `822d57fffffffff` followed
  by two in `82c1affffffffff`. The checked-in expectations were independently
  verified with h3-js 4.1.0.
- The probe rejected a duplicate header and latitude 91. A separate run
  using an empty DuckDB extension directory failed at `LOAD spatial` before
  the query.

The community `h3` extension was absent for this ABI. The probe always uses
`h3o`. Compare the official H3 binding and the community extension on each
target before choosing a production backend. Per-row Python calls here
are for correctness testing only.
