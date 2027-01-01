# The GeoX worker

`geox-worker` runs one job on DuckDB 2.0.1. It reads a job as JSON from standard input and writes a reply as JSON to standard output. The [job module](../src/job.rs) defines both, and [ADR 0002](../docs/adr/0002-duckdb-embedding.md) explains why this is a separate program.

## Build and test on Linux x86-64

Build `geox` and `geox-worker` from the same revision and with the same library setting. Job protocol version 8 supports typed UTC values and additional geometry types. It requires a pinned input descriptor, a sealable snapshot descriptor and typed query parameters. Earlier workers cannot run these jobs. The worker returns the full `output_rows` count with [run metadata](../spec/run.md). A [preview](../spec/preview.md) keeps only a prefix of the result while reading the full query stream, including the validation branches at the end. The output policy applies to the full count.

Run the setup script once from the root of the repository. It downloads 28 MB, checks the pinned SHA-256 and installs the library to `~/.cache/geox-deps/v2.0.1`. Set `GEOX_DEPS` to an absolute path to use another folder.

```sh
scripts/setup-duckdb.sh
export GEOX_DUCKDB_LIB_DIR="$HOME/.cache/geox-deps/v2.0.1"
cargo build --locked -p geox -p geox-worker
cargo test --locked -p geox-worker
cargo test --locked -p geox --test sandbox
```

The build records the DuckDB library directory in both programs. Rebuild both after moving it. A plain `cargo build` builds only the compiler and needs no DuckDB.

## Launch restrictions

Use `geox run` or `geox preview` to launch the worker. The [launcher](../src/run/sandbox/linux.rs) applies the same restrictions to a configured `GEOX_WORKER`. Running a worker executable directly skips the CLI's policy checks and sandbox setup.

The launcher requires Linux x86-64, Landlock ABI 3 or later, seccomp filters, `openat2`, `close_range` with `CLOSE_RANGE_CLOEXEC`, `memfd_create` with `MFD_NOEXEC_SEAL` (Linux 6.3 or later), procfs, and the cgroup v2 hierarchy. It expects the Debian-style loader and runtime library paths listed in the launcher. A failure to install the sandbox returns `GX-RUN-002`. There is no unrestricted retry.

The CLI clears the worker environment, sets its working directory to `/`, and closes inherited descriptors at exec except for standard I/O, the pinned input and one anonymous file for the input copy. It sends the job and receives the reply through pipes. Standard error goes to `/dev/null`. The worker cannot create sockets, spawn processes or threads, change host files or create additional memory files. DuckDB runs with one thread.

Landlock grants file reads for the approved input, the trusted worker, its loader and libraries, and specific kernel files that DuckDB reads during initialization. These are the worker's own `/proc/self/cgroup` and the `cpu.max` and `memory.max` files for its cgroup and ancestors. Metadata such as file status and link targets can still be visible. The launcher trusts the installed binaries, libraries, and kernel filesystems.

## Before opening the dataset

The worker checks the linked DuckDB version and runs a query on the [reference point](../fixtures/first-run/README.md#independent-reference). The registered coordinate and H3 functions must return cell `822d57fffffffff` for latitude 45, longitude 40 and resolution 2. The probe also checks the logical parent, spherical area and boundary against the [H3 reference vectors](../fixtures/spatial-alpha/README.md#h3-reference-vectors). A separate query checks both [distance functions](../spec/spatial-alpha.md#point-distances). It then checks DuckDB's catalog for `read_csv` or `read_parquet`, `parquet_schema` and `parquet_kv_metadata`, depending on the input format. The checks use no dataset rows and install no extensions.

If a capability is missing, `geox run` exits with code 3 and reports `GX-RUN-002`. The diagnostic's `actual.unavailable` field identifies the failed check as `DuckDb`, `H3`, `Distance`, `Csv` or `Parquet`. The result file stays unchanged.

## How the input is read

The CLI passes an `O_PATH` descriptor in addition to the JSON request. The worker requires `input.inherited_fd` to name a descriptor above 2 and `input.path` to be the corresponding `/proc/self/fd/N`. It verifies that the input is a regular file and checks the reopened file's device and inode. Replacing the original path cannot redirect this read.

After the capability checks, the worker copies the input into the CLI's empty, non-executable memory file named by `input.snapshot_fd`. The worker checks the byte count, file size and status change time. It seals the copy against writes, resizing and further seal changes before reading any rows. The CSV header reader, DuckDB and the input hash all use the sealed bytes. A concurrent edit of the original inode during copying can still evade the metadata checks and produce a mix of old and new bytes. Use stable inputs.

The [run manifest](../spec/run.md) identifies this input hash with `input.hash_basis = "sealed_snapshot_after_copy"`. The worker computes the digest over the complete sealed file, including undeclared columns. The CLI hashes the serialized output bytes it submits for publication.

Columns are matched by their exact name in any order. Undeclared scalar columns are ignored. The table `input` names them `c1`, `c2` and so on in the declared order, because DuckDB cannot hold both `lon` and `Lon`. The worker reads the header itself, because DuckDB renames a repeated column without an error.

A CSV file must be UTF-8 with commas, double quotes and one kind of line ending, which is LF or CRLF. Its first line is the header. An empty field is null. The quoted form `""` is an empty text for a String and null for every other type.

| Declared type | CSV values | Parquet types |
|---|---|---|
| `Float64` | decimal numbers such as `-1.5e3`, and `nan` and `inf` in any case | DOUBLE, FLOAT and integers of up to 32 bits |
| `Int64` | an optional sign and digits | signed integers of up to 64 bits and unsigned ones of up to 32 bits |
| `Bool` | `true` and `false` in any case | BOOLEAN |
| `String` | any text | VARCHAR |
| [Typed points](../spec/vector.md) | unsupported | GeoParquet WKB in BYTE_ARRAY, staged as two DOUBLE columns `cN_x` and `cN_y` |

Any other value or type is a `Schema` failure. These rules are stricter than the casts of DuckDB, which round `1.5` to an integer and accept `yes` and `1` as booleans.

## Binding a compiled program

The compiler numbers literal values in typed IR order. The SQL for the result, including its validation branches, contains typed placeholders such as `CAST($1 AS BIGINT)`. The worker binds the separate `query.parameters` values through DuckDB’s prepared statement API. Boolean, signed 64-bit integer and double values keep their types. Strings use UTF-8 byte lengths. A repeated placeholder uses the same value even when the SQL mentions the parameters in a different order.

Each count statement ends at a particular relation and uses the corresponding prefix of the parameter list. The worker checks the number of placeholders before execution. The result statement requires all parameters. Count statements may use fewer. Treat the job as sensitive because it contains literal values and column names.

Input staging matches header names to declared names in Rust. It gives every CSV and Parquet column a positional alias such as `field0` before projecting the declared columns into `input`. Reader SQL contains only generated names, fixed options and a descriptor path constructed from the open file number. CSV conversion errors use bound message strings so that column names stay outside the SQL text.

Engine errors may quote names and values. The bundled worker discards this
text before writing a failure reply. It sends the typed failure and an empty
`message` string for protocol 8 compatibility. The CLI ignores any message
supplied by a configured worker. Treat the protocol as private even on failure.
Jobs contain literals and names, and size failures include the input byte count.

## Limits

- The parent checks `max_input_bytes` before starting the worker. The worker checks the size again before copying. If either check finds an oversized file, `geox run` reports `GX-POLICY-002`, exits with code 6 and leaves the result file unchanged. The effective input limit is at most 256 MiB for a run and 64 MiB for a preview. The launcher also caps `RLIMIT_FSIZE` at the effective input limit to bound the anonymous file.
- A job that declares no column fails, because DuckDB has no table without columns.
- A blank line is skipped in a CSV file with several columns. In a file with one column it is a null value.
- The memory limit applies to DuckDB and separately to an estimate of the collected result. The whole process can therefore use more than the limit.
- The launcher caps the worker's virtual address space at 4 GiB and its descriptor limit at 256. It sets the core file limit to zero. Stricter inherited limits still apply. A worker requiring more address space can fail to start or allocate memory. This virtual address space limit provides no cgroup or resident memory guarantee. See the [worker file and network checks](../docs/worker-lockdown.md).
