# Worker file and network checks

GeoX supports trusted local jobs. On Linux x86-64, `run` and `preview` apply
Landlock and seccomp before executing the worker, including a configured
`GEOX_WORKER`. Setup fails closed when a required control is unavailable. The
parent clears the worker environment and inherited descriptors except for the
approved input, a private snapshot and standard streams. The filter blocks
networking, process creation and host-file mutation. The worker also applies
DuckDB settings in two stages.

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

The [production sandbox tests](../tests/sandbox.rs) separately exercise
kernel-level denials, input pinning and setup failures. Landlock allows reads
of the approved input, the worker and selected loader, library and cgroup
metadata files. It does not hide path metadata. Treat the configured worker
and runtime libraries as trusted: the CLI does not independently verify
worker-reported results or digests.

## Operating system isolation

The worker process gives the CLI a way to enforce the worker deadline and
[handle cancellation](../spec/run.md#cancellation). Seccomp denies worker
process and thread creation. The parent stops and waits for the direct child;
Linux `PR_SET_PDEATHSIG` requests termination when the parent dies. Forced
termination and a failure before those controls are installed require care.

The launcher requires Linux x86-64, Landlock ABI 3 or newer, seccomp,
`openat2`, `close_range`, cgroup v2, `/proc` and non-executable sealable
memory files. It uses specific Debian-style x86-64 loader and library paths.
`run` also requires `O_TMPFILE` and linking support on the output filesystem.
Input and output paths may not cross a mount point below the project root.
Unsupported hosts or filesystems fail rather than retry without protection.

The sandbox narrows the worker's access. It is not a complete hostile
multi-user boundary. At least these gaps remain before making that claim.

| Area | Current behavior | Evidence still needed |
|---|---|---|
| Files | The parent pins an input inode and output directory. The worker seals a bounded anonymous input copy; DuckDB and the hash read that copy. Publication requires an unoccupied name. | A concurrent writer can change the same inode while it is copied, yielding a mixed-time snapshot even if ordinary metadata checks do not detect it. A directory moved after its final check retains its pinned identity. Source and manifest reads and the formatter are not covered by the worker sandbox. |
| Network | Seccomp denies socket operations in the worker, and the launcher clears the environment and extra descriptors. | Broader threat-model and independent platform review are still needed; the parent CLI itself is not network-sandboxed. |
| Resources | The parent limits worker time and reply bytes. The worker has a 4 GiB address-space cap and a 256 MiB input-copy ceiling, while DuckDB has a 1 GiB setting. | These are not whole-job RSS, CPU or cgroup limits. Test peak allocation and platform behavior before treating them as such. |

The [namespace probe](../spikes/worker-isolation/README.md) remains a separate
experiment. It is not the launcher's production sandbox.
