# Read-only preview

Run this command from a project directory with a trusted worker and data you have permission to display.

```sh
geox preview main.geox --limit 1 --json
```

The command reads the dataset and prints the first result records on stdout. Both output modes can expose sensitive values. Treat the rows as untrusted data. The command accepts no output path, grants no write roots or network access and creates no result or manifest file. Use `geox plan` for a static check without reading the dataset.

## Sampling and validation

`--limit` is required and takes a positive decimal integer that fits in an unsigned 64-bit value. The effective display limit is the smallest of the request, 1,000 and `policy.max_output_rows`. A query whose **full** output exceeds the policy fails even when the requested preview fits.

The worker executes the same query as [a run](run.md). It retains the first output rows and drains the result through all validation checks. Counts and aggregates cover the full program. An invalid coordinate that reaches validation beyond the displayed rows still fails the preview. The command returns no rows on failure.

The limit controls display only. GeoX copies the input to a sealed snapshot, hashes it and may scan the snapshot several times. The file size at open is capped at 64 MiB and the worker exchange at 30 seconds, or less when the [manifest policy](manifest.md#policy) requests smaller values. File size does not measure cumulative reads or decompressed data. The engine memory limit is 1 GiB. The worker reply and the encoded array of records each have a separate 4 MiB ceiling. The CLI report adds metadata around that array. The Linux worker sandbox and its limits are described in [worker isolation](../docs/worker-lockdown.md).

On Linux the same [cancellation rules](run.md#cancellation) apply to both commands.
The installed bounded entry point can instead return status 125 with no or a
partial report when supervision or reporting is unconfirmed; discard any
partial report in that case.
When the internal CLI returns a canceled result, it reports `GX-RUN-007`
and no rows.

## Reading a preview

Text mode labels the preview as partial or complete and shows how many output rows were returned. JSON mode adds a [version 2 preview object](schemas/preview-v2.json) to the [diagnostics report](schemas/diagnostics-v1.json) on success. The [version 1 schema](schemas/preview-v1.json) describes older previews.

| Field | Meaning |
|---|---|
| `sampling`, `input_sampled` | Always `output_prefix` and `false`. A prefix can be biased. |
| `ordered` | True when the program establishes a final sort order. Otherwise the prefix can vary across executions. |
| `requested_limit`, `effective_limit` | Requested and permitted display row counts. |
| `counts` | [Full query counts](run.md#row-counts). Here `output` counts every output row before sampling. |
| `rows`, `returned` | Records in the prefix and their number, equal to the smaller of `effective_limit` and `counts.output`. |
| `partial` | True exactly when `returned < counts.output`. An empty result and an exact fit are complete. |
| `policy` | Effective file, output row, worker time, memory and reply limits. `network` and `write` are false. |

For the [first-run fixture](../fixtures/first-run/README.md) at limit 1 the single group is complete and its event count is 2. With `multi-cell.csv` the same program returns one of two groups and sets `partial` to true.

A [CSV zone join](spatial-join.md#file-backed-zones) includes the same
`join_inputs` snapshot fingerprints, byte totals and row counts as a run.
The prefix limit applies after both complete inputs are processed.
