# Linux worker isolation experiment

This optional experiment runs the trusted GeoX worker against synthetic files
in private Linux namespaces. It leaves normal `geox run` and `geox preview`
unchanged. It does not establish that GeoX can run hostile jobs safely.

## Reproduce the experiment

Use Python 3.11 or newer, the project's Rust toolchain, a trusted build of
`geox-worker` with job protocol 6,
and the [pinned DuckDB library](../../worker/README.md#build-and-test-on-linux-x86-64).
The probe assumes a Debian-style Linux x86-64 loader and library layout. It
uses `unshare`, `bwrap`, `dash`, `readlink` and `cat` from `/usr/bin`. The host must
permit nested user namespaces, private network and PID namespaces, a private
proc mount and read-only file descriptor binds. The snapshot requires
`memfd_create` with `MFD_NOEXEC_SEAL` (Linux 6.3 or newer). Run as an ordinary user.

From the repository root with the Rust crates and DuckDB already cached, run

```sh
export GEOX_DUCKDB_LIB_DIR="$HOME/.cache/geox-deps/v2.0.1"
cargo build --offline --locked -p geox-worker
python3 -B spikes/worker-isolation/probe.py target/debug/geox-worker "$GEOX_DUCKDB_LIB_DIR/libduckdb.so"
```

The probe prints a summary and exits with 0 on success. Exit 2 reports a
missing prerequisite or a denied preflight. Exit 1 reports a failed check,
unexpected worker result or timeout. It never retries outside the namespaces
or changes host settings. Each child has a ten-second timeout. Python stops
and waits for the direct child on timeout, and Bubblewrap uses
`--die-with-parent`. After preflight the probe compiles [a small
bootstrap](start.rs) with `rustc` in a temporary directory, which it cleans up
on exit. It opens fixture descriptors read-only and writes no result files.

The failure-path tests use simulated children and need no namespace support.

```sh
python3 -B -m unittest discover -s spikes/worker-isolation -v
```

## Checks and limits

A separate inspection child checks for a different network namespace, only
loopback, no IPv4 routes, zero effective capabilities, and read-only mounts.
Each job then starts in its own namespaces with the same options. The worker
sees the worker and bootstrap executables, selected runtime libraries, a
private read-only `/proc`, and one read-only fixture mounted from a descriptor
at `/input`. The inspection tools are absent from worker jobs. Namespace
children start with an empty environment.

For every job the bootstrap checks that the original host path returns
`ENOENT`. It opens `/input` with `O_PATH` inside the namespace on descriptor 3
and replaces itself with `/worker`. The worker also inherits a fresh
non-executable memory file created by the probe. After the worker exits,
the probe checks that the snapshot is sealed and contains exactly the fixture
bytes, including in cases where parsing or coordinate checks fail.

The probe sends a fixed job directly to the worker. It checks that
`reordered.csv` and `pings.parquet` both produce cell `822d57fffffffff` with
two events, three input rows, two processed rows, one group, one output row
and the expected input digest. It also checks rejection of duplicate headers,
invalid coordinates and a separate malformed job that names the host path
instead of the inherited descriptor. That rejection must leave the memory
file empty.

On 2027-01-01 these checks passed on Linux 6.18.58.1 WSL2 x86-64 with
Bubblewrap 0.9.0. On that host Bubblewrap's own network setup could not open
a routing socket. The probe uses `unshare` to create an empty network
namespace first and leaves loopback down. Other hosts may prohibit the
experiment entirely.

This checks a fixed set of operations. It does not test CLI publication,
concurrent input replacement, arbitrary socket operations or child process
trees. A read-only file can still change on the host, and proc mount metadata
can reveal backing paths. Captured output from the trusted worker has no
independent byte limit here. The probe launches the worker directly and adds
no system call filter, CPU budget or whole-process memory limit. Normal
GeoX launches apply a separate mandatory sandbox. See the
[remaining isolation gaps](../../docs/worker-lockdown.md#operating-system-isolation).
