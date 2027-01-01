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
marker from stdout. The [measurement harness](../benchmarks/weather.py)
discards stderr. Linux `wait4` includes CPU time for the CLI and its reaped
worker. RSS is the maximum for a single process and can include inherited
memory before exec. Fixture generation ran separately. These single samples
do not measure simultaneous peak memory, isolate decompression costs or
establish a resource budget. Whole-job enforcement and independent review
remain open.
