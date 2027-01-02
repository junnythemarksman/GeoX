# Run manifest

`geox run main.geox --output out/result.json --json` writes the records to a new output file and prints one [diagnostics report](schemas/diagnostics-v1.json) on stdout. A successful report includes `counts` and `run`. The latter is the [version 4 run manifest](schemas/run-v4.json); the [version 3](schemas/run-v3.json), [version 2](schemas/run-v2.json) and [version 1](schemas/run-v1.json) schemas describe earlier reports. Save the report to keep the manifest. GeoX creates no second file. The output name must be absent: an existing file or symbolic link is never replaced.

The default installed bounded entry point adds a supervisor around the
internal CLI. If supervision or reporting is interrupted or cannot be
verified, it exits 125 and may emit no JSON or a partial report. Discard
partial reports and inspect the destination before retrying: the output may
already have been published. The internal CLI's report and cancellation
rules below apply when the supervisor returns the completed CLI result.

On Linux, every result format is staged with owner-only permissions (creation
mode `0600`, previously `0666`). The umask or directory ACL can restrict
access further. Use a private directory and review permissions before sharing.
Redirected stdout, including saved reports and previews, has its own permissions.

The CLI limits every published file to 64 MiB, independently of the worker
reply limit. It counts all encoded bytes, including repeated property names,
GeoJSON feature structure and GeoParquet metadata, before allocating the file
buffer. Larger files give `GX-RUN-006` and leave the destination unchanged.
An inherited Linux file size limit (`RLIMIT_FSIZE`) can also stop the
worker's input snapshot (`GX-RUN-001`) or the CLI's output staging
(`GX-RUN-006`). Both failures leave the destination unchanged. Ensure the
diagnostics stream itself can accept the report.

## Cancellation

On Linux, press Ctrl+C or send `SIGINT` or `SIGTERM` to the CLI while a run or
[preview](preview.md) executes. After static checks and worker discovery, the
CLI listens for cancellation. A canceled command stops and waits for its worker,
reports `GX-RUN-007` and exits with 6. The error report omits result records,
counts and the run manifest. A worker timeout still reports `GX-RUN-004`.

The parent checks for cancellation while waiting for the worker. A file
operation already in progress can delay the response. For a run, the last
check comes after staging and syncing the unnamed temporary file, immediately
before linking it to the new output name. If canceled there, GeoX discards the
temporary file. After that check, publication proceeds and its outcome stands.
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
| `input.hash` | Bytes in the sealed input copy used by the worker, as described below. |
| `output.hash` | Exact bytes supplied for publication. JSON and GeoJSON include their final newline. GeoParquet includes the complete binary footer. A program without a final ordering guarantee can return the same rows in a different order. |

`plan.operations` lists the operations in execution order. `plan.effects` lists the distinct logical effects. The CLI performs publication separately. The input carries its dataset name and format. Both input and output include their byte lengths and ordered IR schemas, with IDs, names, nullability and type information such as `Point<OGC:CRS84>`, `Point<EPSG:3857>` or `H3Cell<2>`. A geographic point is a JSON object with `lon` and `lat` in degrees. A Web Mercator point has `x` and `y` in projected metres. Polygon and MultiPolygon values use nested XY arrays with [explicit field metadata](vector.md#polygon-and-multipolygon-columns). A plan hash alone cannot identify the input contents or the engine.

[H3 outputs](spatial-alpha.md#h3-hierarchy-boundary-and-area) use lowercase hexadecimal strings for cell IDs, closed arrays of `[longitude, latitude]` pairs in degrees for spherical boundaries and JSON numbers in square metres for cell areas. A `.geojson` destination selects the supported [GeoJSON output](vector.md#export-geojson).

`versions` records compiler, language, IR, worker and job protocol versions, the checked DuckDB version and the pinned Rust H3 implementation. A spatial join or polygon scan also records its verified GEOS version. The worker loads no DuckDB extensions. `policy` describes the [effective grant](manifest.md#policy) and the fixed resource limits. The worker's Linux sandbox and its limitations are described in [worker isolation](../docs/worker-lockdown.md).

`occurrence.started_unix_ms` is the wall clock at the start of the command in milliseconds since the Unix epoch, or null if the clock predates the epoch. `elapsed_ms` measures monotonic time from before static checking through publication. The worker timeout covers only the worker exchange. Neither time enters a hash.

## Input hash and its limits

The worker checks the pinned input descriptor and copies the file into a bounded anonymous memory file after capability checks. It seals that copy before CSV or Parquet parsing. DuckDB and the input hash read the same sealed bytes, including undeclared columns. Copying and hashing count toward the worker deadline. The effective input cap is at most 256 MiB for a run and 64 MiB for a preview, further narrowed by the manifest. It does not measure decompressed data or cumulative I/O.

`input.hash_basis` is `sealed_snapshot_after_copy`. A short read, a read error or a detected change in size or file status change time during copying fails the run before publication. The sealed copy ensures the digest and DuckDB see the same bytes, but it does not prove that a file being modified during the copy represented one instant in time. Use stable input when a point-in-time snapshot is required. The CLI trusts the configured worker's reported digest.

The manifest omits paths, policy roots, SQL, expressions and records. It exposes dataset and field names, counts and hashes, which can identify a known file. Treat reports as project metadata when sharing them.

## Row counts

`run.counts` and the original top-level `counts` contain the same values. For the first-run example, three rows go in, one is filtered out and two contribute to one group and one output record.

For pipelines without a spatial join the following rules apply.

- `input` counts the rows staged by the worker. `processed` counts those reaching the first aggregation, or those remaining after all filters if there is no aggregation.
- `filtered` equals `input - processed`. A filter after the first aggregation can reduce the output without changing this count.
- `invalid` is zero on success. An invalid coordinate that reaches `point` fails the run with `GX-DATA-001`. A geographic point outside the square map extent that reaches `web_mercator` fails with `GX-DATA-002`. Both failures exit with 5 and publish no output.
- `groups` counts the rows produced by the first aggregation. Without an aggregation, it equals `processed` and `output`.
- `output` counts the published records. The parent checks `output <= groups <= processed <= input` before publication.

With a [spatial join](spatial-join.md), `processed` counts left rows entering
the join and `filtered` counts only earlier drops. The additional `counts.join`
object records `left`, `matched`, `unmatched`, `multi_match` and `pairs` before
subsequent stages. The parent checks that matched and unmatched sum to
`left = processed <= input`. Each matched row contributes one pair, plus
one through the zone count minus one extra pairs per multiply matched row.
The parent checks these bounds and `output <= groups <= pairs`. Without
aggregation `groups = output`. Without any later filter or aggregation
`output = pairs`. The run records the verified GEOS version in `versions.geos`.

A CSV zone join also returns `join_inputs`. Its `left` and `right` objects
identify the point and zone snapshots by dataset name, format, row count,
bytes, hash and hash basis. `combined_bytes` is the sum of both snapshot
sizes. The existing `input` object and `counts.input` describe the left file.
Each fingerprint covers the sealed bytes used in its own worker. The two
files can change independently between copies.
