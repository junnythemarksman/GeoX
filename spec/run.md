# Run manifest

`geox run main.geox --output out/result.json --json` writes the records to the output file and prints one [diagnostics report](schemas/diagnostics-v1.json) on stdout. A successful report includes `counts` and `run`. The latter is the [version 1 run manifest](schemas/run-v1.json). Save the report to keep the manifest. GeoX creates no second file. If validation, execution or publication fails, the error report omits both fields and any existing result remains unchanged.

## Cancellation

On Linux, press Ctrl+C or send `SIGINT` or `SIGTERM` to the CLI while a run or
[preview](preview.md) executes. After static checks and worker discovery, the
CLI listens for cancellation. A canceled command stops and waits for its worker,
reports `GX-RUN-007` and exits with 6. The error report omits result records,
counts and the run manifest. A worker timeout still reports `GX-RUN-004`.

The parent checks for cancellation while waiting for the worker. A file
operation already in progress can delay the response. For a run, the last
check comes after staging and syncing the temporary file, immediately before
the rename. If canceled there, GeoX discards the temporary file and keeps the
prior output. After that check, the rename proceeds and its outcome stands.
For a preview, the last check comes before returning the validated rows to
the CLI for display. A later signal cannot retract a result.

Forced termination such as `SIGKILL` bypasses this cleanup. See the
[limits of worker isolation](../docs/worker-lockdown.md#operating-system-isolation).

## What a run records

All hashes start with `sha256:` and have 64 lowercase hexadecimal digits. Each hash covers a different value.

| Field | Meaning |
|---|---|
| `source_hash` | Exact source bytes read by the compiler, including comments and line endings. |
| `plan.semantic_hash` | The [canonical typed IR](plan.md#the-semantic-hash), as in `geox plan`. A comment changes the source hash while preserving this one. |
| `input.hash` | Bytes read from the opened descriptor after staging, as described below. |
| `output.hash` | Exact JSON bytes supplied for publication, including the final newline. A program without a final ordering guarantee can return the same rows in a different order. |

`plan.operations` lists the operations in execution order. `plan.effects` lists the distinct logical effects. The CLI performs publication separately. The input carries its dataset name and format. Both input and output include their byte lengths and ordered IR schemas, with IDs, names, nullability and type information such as `Point<OGC:CRS84>` or `H3Cell<2>`. A plan hash alone cannot identify the input contents or the engine.

`versions` records compiler, language, IR, worker and job protocol versions, the checked DuckDB version and the pinned Rust H3 implementation. This worker loads no extensions. `policy` describes the [effective grant](manifest.md#policy) for the run and the [fixed engine and reply limits](../README.md#what-a-run-may-do). The grant allows no network access. These settings do not provide operating system isolation.

`occurrence.started_unix_ms` is the wall clock at the start of the command in milliseconds since the Unix epoch, or null if the clock predates the epoch. `elapsed_ms` measures monotonic time from before static checking through publication. The worker timeout covers only the worker exchange. Neither time enters a hash.

## Input hash and its limits

The worker checks the size on the opened descriptor before reading any data. DuckDB copies the declared columns into its input table. The worker then rewinds the same descriptor and reads exactly the original file length in bounded chunks. This extra pass covers the whole file, including undeclared columns, and consumes time under the worker deadline. `max_input_bytes` limits the size of the file at open time. It does not measure cumulative I/O.

`input.hash_basis` is `descriptor_after_staging`. A short read, a read error or a detected change in size or file status change time fails the run before publication. These checks cannot prove that the bytes hashed are the bytes DuckDB scanned. Concurrent writers can make the reads disagree, including through same-size changes. Use a stable local input and a trusted worker. The manifest provides no snapshot or attestation.

The manifest omits paths, policy roots, SQL, expressions and records. It exposes dataset and field names, counts and hashes, which can identify a known file. Treat reports as project metadata when sharing them.

## Row counts

`run.counts` and the original top-level `counts` contain the same values. For the first-run example, three rows go in, one is filtered out and two contribute to one group and one output record.

- `input` counts the rows staged by the worker. `processed` counts those reaching the first aggregation, or those remaining after all filters if there is no aggregation.
- `filtered` equals `input - processed`. A filter after the first aggregation can reduce the output without changing this count.
- `invalid` is zero on success. An invalid coordinate that reaches validation fails the run.
- `groups` counts the rows produced by the first aggregation. Without an aggregation, it equals `processed` and `output`.
- `output` counts the published records. The parent checks `output <= groups <= processed <= input` before publication.
