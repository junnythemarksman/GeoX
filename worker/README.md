# The GeoX worker

`geox-worker` runs one job on DuckDB 2.0.1. It reads a job as JSON from standard input and writes a reply as JSON to standard output. The [job module](../src/job.rs) defines both, and [ADR 0002](../docs/adr/0002-duckdb-embedding.md) explains why this is a separate program.

## Build and test on Linux x86-64

Build `geox` and `geox-worker` from the same revision. Job protocol version 4 requires typed query parameters. Earlier workers cannot run these jobs. The worker returns the full `output_rows` count with [run metadata](../spec/run.md). A [preview](../spec/preview.md) keeps only a prefix of the result while reading the full query stream, including the validation branches at the end. The output policy applies to the full count.

Run the setup script once from the root of the repository. It downloads 28 MB, checks the pinned SHA-256 and installs the library to `~/.cache/geox-deps/v2.0.1`. Set `GEOX_DEPS` to an absolute path to use another folder.

```sh
scripts/setup-duckdb.sh
export GEOX_DUCKDB_LIB_DIR="$HOME/.cache/geox-deps/v2.0.1"
cargo build --locked -p geox-worker
cargo test --locked -p geox-worker
```

The program stores the path of the library, so it stops working when that folder moves. A plain `cargo build` or `cargo test` builds only the compiler and needs no DuckDB.

## Before opening the dataset

The worker checks the linked DuckDB version and runs a query on the [reference point](../fixtures/first-run/README.md#independent-reference). The registered coordinate and H3 functions must return cell `822d57fffffffff` for latitude 45, longitude 40 and resolution 2. It then checks DuckDB's catalog for `read_csv` or both `read_parquet` and `parquet_schema`, depending on the input format. The checks use no dataset rows and install no extensions.

If a capability is missing, `geox run` exits with code 3 and reports `GX-RUN-002`. The diagnostic's `actual.unavailable` field identifies the failed check as `DuckDb`, `H3`, `Csv` or `Parquet`. The result file stays unchanged.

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

## Binding a compiled program

The compiler numbers literal values in typed IR order. The SQL for the result, including its validation branches, contains typed placeholders such as `CAST($1 AS BIGINT)`. The worker binds the separate `query.parameters` values through DuckDB’s prepared statement API. Boolean, signed 64-bit integer and double values keep their types. Strings use UTF-8 byte lengths. A repeated placeholder uses the same value even when the SQL mentions the parameters in a different order.

Each count statement ends at a particular relation and uses the corresponding prefix of the parameter list. The worker checks the number of placeholders before execution. The result statement requires all parameters. Count statements may use fewer. Treat the job as sensitive because it contains the values and the input path.

Input staging matches header names to declared names in Rust. It gives every CSV and Parquet column a positional alias such as `field0` before projecting the declared columns into `input`. Reader SQL contains only generated names, fixed options and a descriptor path constructed from the open file number. CSV conversion errors use bound message strings so that column names stay outside the SQL text. Worker errors can contain names and values. The CLI suppresses those details.

## Limits

- The parent checks `max_input_bytes` before starting the worker. The worker checks the size again on the opened file before reading a CSV header or Parquet metadata. If either check finds an oversized file, `geox run` reports `GX-POLICY-002`, exits with code 6 and leaves the result file unchanged. This limit applies to the file size at open time. It does not count bytes read or prevent a concurrent writer from growing the file during the scan.
- A job that declares no column fails, because DuckDB has no table without columns.
- A blank line is skipped in a CSV file with several columns. In a file with one column it is a null value.
- The memory limit applies to DuckDB and separately to an estimate of the collected result. The whole process can therefore use more than the limit.
- The lockdown is made of DuckDB settings and is not a sandbox. The operating system still has to isolate a hostile job. See the [worker file and network checks](../docs/worker-lockdown.md).
