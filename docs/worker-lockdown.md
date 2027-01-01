# Worker file and network checks

GeoX supports trusted local jobs. The parent grants no network access, even
when the manifest requests it. The worker applies DuckDB settings in two
stages.

1. On startup the worker disables automatic installation and loading of
   extensions. It still needs local file access to stage the CSV or Parquet
   dataset. It checks the file type before opening the path and again on the
   opened descriptor. The first check rejects an existing named pipe without
   waiting for a writer.
2. After staging, the worker disables DuckDB's local filesystem and external
   access, then locks the configuration before running the query.

The [offline tests](../worker/src/tests/lockdown.rs) check the settings and
ask the pinned engine to read remote CSV and Parquet files and install an
extension. Each attempt must return DuckDB's permission error for a disabled
filesystem. The URLs use loopback and port zero. A missing extension, a failed
connection or a DNS error would fail the test.

After the [worker setup](../worker/README.md#build-and-test-on-linux-x86-64),
run the checks with the cached dependencies.

```sh
cargo test --locked --offline -p geox-worker tests::lockdown
```

These checks cover the tested DuckDB operations. They do not monitor sockets
or restrict system calls. The worker retains the operating system permissions
of the caller. Another process can still change a path between the file type
check and the open. A replacement pipe can block the worker until the parent
enforces the deadline. Use stable inputs and trusted project directories.

## Operating system isolation

The worker process gives the CLI a way to enforce the worker deadline and
[handle cancellation](../spec/run.md#cancellation). The parent stops and
waits for the direct child. It has no general way to stop descendants of a
replacement worker, or to clean up if the parent is killed. Only use a trusted
worker binary and libraries.

The Linux x86-64 development environment reviewed on 2027-01-01 had a
read-only cgroup v2 mount. The process's `cpu.max`, `memory.max` and
`pids.max` files allowed no per-job configuration. Its existing seccomp
filter belonged to the environment. GeoX installed no filter of its own.
These observations describe this environment only. To inspect another Linux
host, check `/proc/self/cgroup`, `/proc/self/mountinfo` and the `Seccomp`
and `NoNewPrivs` fields in `/proc/self/status`.

A separate Linux deployment for untrusted jobs would need to address at
least these gaps before claiming isolation.

| Area | Current behavior | Evidence still needed |
|---|---|---|
| Files | The worker opens the input by path and DuckDB reopens it through `/proc/self/fd`. | A supervisor exposes the approved input read-only, keeps output outside the worker and restricts the remaining filesystem. Test descriptor access, hard links, path replacement and attempted writes. |
| Network | The DuckDB settings cover tested SQL operations. | Restrict sockets at the OS level, remove inherited credentials and descriptors, and verify denial independently of DuckDB. |
| Resources | Engine memory and result estimates leave other allocations outside the budget. The parent limits reply bytes and elapsed worker time. | A supervisor with delegated resource controls limits the entire job's memory, CPU and process count. Test peak allocation, descendant cleanup and parent death. |

No such supervised mode ships today. A future mode would have to reject a
job when it cannot establish the required controls before opening the data.
