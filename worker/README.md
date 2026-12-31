# The GeoX worker

`geox-worker` runs one job on DuckDB 2.0.1. It reads a job as JSON from standard input and writes a reply as JSON to standard output. The [job module](../src/job.rs) defines both, and [ADR 0002](../docs/adr/0002-duckdb-embedding.md) explains why this is a separate program.

## Build and test on Linux x86-64

Run the setup script once from the root of the repository. It downloads 28 MB, checks the pinned SHA-256 and installs the library to `~/.cache/geox-deps/v2.0.1`. Set `GEOX_DEPS` to an absolute path to use another folder.

```sh
scripts/setup-duckdb.sh
export GEOX_DUCKDB_LIB_DIR="$HOME/.cache/geox-deps/v2.0.1"
cargo build --locked -p geox-worker
cargo test --locked -p geox-worker
```

The program stores the path of the library, so it stops working when that folder moves. A plain `cargo build` or `cargo test` builds only the compiler and needs no DuckDB.

## How the input is read

Columns are matched by their exact name in any order, and undeclared columns are ignored. The table `input` names them `c1`, `c2` and so on in the declared order, because DuckDB cannot hold both `lon` and `Lon`. The worker reads the header itself, because DuckDB renames a repeated column without an error.

A CSV file must be UTF-8 with commas, double quotes and one kind of line ending, which is LF or CRLF. Its first line is the header. An empty field is null. The quoted form `""` is an empty text for a String and null for every other type.

| Declared type | CSV values | Parquet types |
|---|---|---|
| `Float64` | decimal numbers such as `-1.5e3`, and `nan` and `inf` in any case | DOUBLE, FLOAT and integers of up to 32 bits |
| `Int64` | an optional sign and digits | signed integers of up to 64 bits and unsigned ones of up to 32 bits |
| `Bool` | `true` and `false` in any case | BOOLEAN |
| `String` | any text | VARCHAR |

Any other value or type is a `Schema` failure. These rules are stricter than the casts of DuckDB, which round `1.5` to an integer and accept `yes` and `1` as booleans.

## Limits

- A job that declares no column fails, because DuckDB has no table without columns.
- A blank line is skipped in a CSV file with several columns. In a file with one column it is a null value.
- The memory limit applies to DuckDB and separately to an estimate of the collected result. The whole process can therefore use more than the limit.
- The lockdown is made of DuckDB settings and is not a sandbox. The operating system still has to isolate a hostile job.
