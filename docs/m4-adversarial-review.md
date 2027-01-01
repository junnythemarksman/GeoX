# M4 denial, privacy and resource regression checks

On 2027-01-01 these checks exercised the trusted-local profile in the
[security and privacy review](m4-security-review.md). The working tree
included changes on top of `51163c47e80cd263b77a7df8066fd2fb6016e33d`.
Independent adversarial review and owner approval of a fixed release
candidate remain open.

## Findings

- **Failure privacy.** The bundled worker formerly sent internal error text
  through the private pipe. Both CLI execution paths already ignored it.
  A malformed numeric field and a duplicate undeclared header each placed
  a synthetic marker in an internal error. The [worker](../worker/src/main.rs)
  now discards this text before serialization. The [regression test](../worker/src/tests/lockdown.rs)
  checks the entire failed reply, including the empty protocol 8 `message`
  field and distinct `Schema` and `DuplicateHeader` categories. Jobs, successful
  replies and size diagnostics can still contain sensitive data.
- **Input ceilings.** With a 1 GiB manifest allowance, the
  [launcher tests](../tests/sandbox.rs) set sparse file lengths one byte above
  64 MiB for preview and 256 MiB for run. Both commands returned
  `GX-POLICY-002` and exit 6 with the correct size and limit. An inotify watch
  observed no input read. There were no result fields, stderr or output files.
  A separate worker test passed a 256 MiB plus one byte file with the job
  limit set to the maximum unsigned 64-bit value. The worker enforced its own
  ceiling and preserved the reported byte count.
- **CLI thread limits.** The CLI used to panic and exit 101 when the OS
  refused a worker communication thread, skipping the usual worker cleanup.
  The [launcher](../src/run.rs) now handles both thread creation errors
  through the path that stops and waits for the worker. The
  [regression test](../tests/it/run.rs) sets a 128 MiB address-space limit
  in each CLI subprocess. A 256 MiB minimum stack prevents the job writer
  from starting during a run. An 80 MiB minimum allows the writer but
  prevents the preview reply reader from starting while the synthetic
  worker leaves the job pipe undrained. Both commands returned
  `GX-RUN-001` and exit 5 with empty stderr, no result fields and an
  unchanged output directory. This covers thread setup only. Other
  allocation failures can still terminate the process.
- **Denied operations.** The launcher suite checked denied socket creation,
  sibling file access, inherited descriptors and failure of required setup
  steps. DuckDB tests required an explicit permission error on remote reads
  and extension installation. The [CLI cases](../tests/it/run.rs) also
  exercised cancellation, timeouts, excessive replies and fresh publication.

## Reproduction

These checks passed offline on WSL2 Linux x86-64 with Rust 1.95.0 and the
verified DuckDB 2.0.1 shared library. From the checkout with the
[dependencies prepared](install-linux.md), use the same build directory
and library settings for all commands.

```sh
scripts/setup-duckdb.sh --verify "$GEOX_DUCKDB_LIB_DIR/libduckdb.so"
cargo build --locked --offline -p geox -p geox-worker
cargo test --locked --offline -p geox --test sandbox
cargo test --locked --offline -p geox --test it 'run::'
cargo test --locked --offline -p geox-worker
python3 -I fixtures/first-run/acceptance.py "${CARGO_TARGET_DIR:-target}/debug/geox"
```

To repeat just the thread setup check, run
`cargo test --locked --offline -p geox --test it pipe_thread_creation_failure_returns_a_diagnostic_without_results`.
The test sets `RUST_MIN_STACK` and `RLIMIT_AS` for its subprocesses.

Nine launcher tests, 55 CLI integration tests, 61 worker tests and the
first-run acceptance suite passed. The sparse files exercise size checks.
Peak resident memory, decompression costs and whole-job CPU use were
unmeasured. The [worker limits](worker-lockdown.md) still apply. This
evidence covers one prepared host and provides no hostile multi-user
isolation guarantee.

## Compressed input and preview limits

On 2027-01-01 the [resource checks](../scripts/test-resource-limits.py)
passed six cases on WSL2 Linux x86-64 with a matching debug pair from
the working tree based on `a264201f6a3a99164a343cef5e4ca8225c29d51c`.
Use the [install CI Python environment](ci.md#repeat-on-a-prepared-host)
with PyArrow 23.0.0 and both binaries built as above.

```sh
python3 scripts/test-resource-limits.py "${CARGO_TARGET_DIR:-target}/debug/geox"
```

Each synthetic Zstandard-compressed Parquet file contained 256 strings
across four row groups. The manifest requested exactly the file length.
Repeated field names appear in the preview records but are absent from
the worker's row arrays. This lets the test distinguish the two independent
[preview ceilings](../spec/preview.md#sampling-and-validation).

| Case | File bytes | Outcome | User + system CPU (s) | Largest process RSS (KiB) |
|---|---:|---|---:|---:|
| Preview exactly 4 MiB of compact JSON records | 1,695 | Complete | 0.639 | 74,052 |
| Preview one byte more | 1,689 | `GX-RUN-004`, `max_preview_bytes` | 0.382 | 74,024 |
| Preview with worker reply over 4 MiB | 1,712 | `GX-RUN-004`, `max_reply_bytes` | 0.252 | 74,296 |
| Run with 255 rows allowed | 1,689 | `GX-RUN-003` | 0.107 | 74,068 |
| Preview one row with 255 rows allowed | 1,689 | `GX-RUN-003` | 0.104 | 73,924 |
| Run with 256 rows allowed | 1,689 | Published | 0.622 | 73,984 |

Both successes matched all records and counts. Each failure exited 6,
left the output directory empty and omitted result fields and the synthetic
marker from stdout. That version of the [measurement harness](../benchmarks/weather.py)
discarded stderr. Linux `wait4` includes CPU time for the CLI and its reaped
worker. RSS is the maximum for a single process and can include inherited
memory before exec. Fixture generation ran separately. These single samples
do not measure simultaneous peak memory, isolate decompression costs or
establish a resource budget. Whole-job enforcement and independent review
remain open.

## Publication permissions and inherited file-size limits

On 2027-01-01 the working tree based on
`0c1b48f4fa4d3d5a266d52ae28210b6a1671b44d` passed twelve compressed-input
checks with the matching debug pair on the same prepared WSL2 host. Repeat
the resource command above with PyArrow 23.0.0 and util-linux
`/usr/bin/prlimit`. The runner checks stderr and the complete diagnostic
category, expected value and redacted actual value. Each of the nine
failures left the output directory empty and omitted both results and the
private marker from stdout.

The six new cases had these outcomes.

| Condition | Command | Outcome | Largest sampled RSS sum (KiB) |
|---|---|---|---:|
| Required string null at row 256 | Run | Exit 5, `GX-SCHEMA-002` | 73,260 |
| Same, preview limit 1 | Preview | Exit 5, `GX-SCHEMA-002` | 72,644 |
| 1,694 byte file limit, 1,695 byte input | Run | Exit 5, `GX-RUN-001` | 63,888 |
| Same | Preview | Exit 5, `GX-RUN-001` | 62,296 |
| 4,194,304 byte file limit, output one byte larger | Run | Exit 5, `GX-RUN-006` | 79,792 |
| 4,194,305 byte file limit, including final newline | Run | Published complete records | 78,432 |

The [CLI listener](../src/run_command/interrupts.rs) temporarily ignores
`SIGXFSZ` during execution, including in the worker it starts. Writes still
fail at the inherited limit. The CLI can now handle the staging error and
discard the unnamed file. A worker crash also maps to `GX-RUN-001`, so
the test rejects crash metadata. The listener restores the previous signal
dispositions before printing the report. A limit on a redirected report
file can still interrupt reporting. Library callers control their own signals.

The [launcher test](../tests/sandbox.rs) sets a zero umask and checks the
same one-byte boundary with a synthetic worker. The result was mode `0600`
at the exact limit. The [CLI integration test](../tests/it/run.rs) also
checks that refusing a prior file preserves its mode and contents. See
the [user-visible permission change](../spec/run.md).

The resource runner samples resident page counts from Linux `/proc` for
the CLI and its direct child during the same polling interval. It waits up
to 2 ms between samples. Reads occur sequentially and can miss short peaks.
If a required entry is missing or unreadable, the runner skips that sample.
When `rss_samples` is zero, `sampled_rss_sum_kib` is JSON `null`. A numeric
zero means a complete observation measured zero resident pages. The
`with_child` counter tracks complete samples that included the worker.
Shared mappings can count twice, and the sum omits kernel costs such as
unmapped snapshot pages. The harness still records Linux `wait4` CPU and
single-process high-water marks separately. These observations cover one
workload. Whole-job memory and CPU enforcement, independent review and
release decisions remain open.

## Encoded file limit and proportional memory

On 2027-01-01 a working tree based on
`b5207630d5d3b21beb12b3134b4455aceea126d5` passed five sampling tests and
fourteen resource cases on WSL2 Linux x86-64. Use the matching debug pair
from the reproduction steps above with PyArrow 23.0.0 and util-linux.
Allow space for a 64 MiB output under the temporary directory. The harness
allows 30 seconds per CLI invocation, including publication. The manifest's
15-second timeout applies only to the worker exchange.

```sh
python3 scripts/test_resource_sampling.py
python3 scripts/test-resource-limits.py "${CARGO_TARGET_DIR:-target}/debug/geox"
```

The two additional runs exercised the CLI's [encoded file limit](../spec/run.md)
with a real worker. The 3,602 positional rows contain short strings with
UTF-8, a newline and a quotation mark. The CLI repeats a long field name
when writing each record. The runner checked every output byte, the final
newline, length, SHA-256 and permissions at the exact limit. Adding one
ASCII byte to a single string left the destination empty. The runner
checks that the diagnostic identifies the 64 MiB limit because unrelated
publication errors share the same code. Across all cases
the runner checked that the synthetic marker stayed out of failure reports
and successful metadata, allowing it in preview rows and output records.

| Encoded bytes | Input bytes | Result | Largest sampled RSS sum (KiB) | Largest sampled PSS sum (KiB) | User + system CPU (s) |
|---:|---:|---|---:|---:|---:|
| 67,108,864 | 62,545 | Published | 72,188 | 70,333 | 5.698 |
| 67,108,865 | 62,561 | Exit 5, `GX-RUN-006` | 64,556 | 38,479 | 2.044 |

The runner skips both measurements if the process list contains duplicate
or invalid IDs or the page counts are missing or malformed. It also sums
proportional set size (PSS) from `smaps_rollup`
for the same list of processes as each complete RSS sample. PSS apportions
shared pages across mappings. Missing or malformed rollups skip only the
PSS observation. `pss_samples` counts complete observations and
`pss_with_child` counts those including the worker. The largest recorded
sum, `sampled_pss_sum_kib`, is null without a complete observation.
The two runs had 37 and 39 PSS samples with a worker, respectively.
Other processes mapping the same pages can affect these values.
RSS and PSS maxima can occur at different times, including after the
worker exits. Sequential polling can miss peaks and adds measurement
overhead. Unmapped file cache and other kernel costs remain outside these
sums. These single observations establish neither whole-job memory or CPU
quotas nor release readiness.
