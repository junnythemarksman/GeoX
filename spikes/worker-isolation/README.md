# Linux worker isolation experiment

This optional experiment runs the trusted GeoX worker against synthetic files
in private Linux namespaces. It leaves normal `geox run` and `geox preview`
unchanged. It does not establish that GeoX can run hostile jobs safely.

## Reproduce the experiment

Use Python 3.11 or newer, a trusted build of `geox-worker` with job protocol 4,
and the [pinned DuckDB library](../../worker/README.md#build-and-test-on-linux-x86-64).
The probe assumes a Debian-style Linux x86-64 loader and library layout. It
uses `unshare`, `bwrap`, `dash`, `readlink` and `cat` from `/usr/bin`. The host must
permit nested user namespaces, private network and PID namespaces, a private
proc mount and read-only file descriptor binds. Run as an ordinary user.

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
`--die-with-parent`. The probe opens fixture descriptors read-only and writes
no output files.

The failure-path tests use simulated children and need no namespace support.

```sh
python3 -B -m unittest discover -s spikes/worker-isolation -v
```

## Checks and limits

A separate inspection child checks for a different network namespace, only
loopback, no IPv4 routes, zero effective capabilities, and read-only mounts.
Each job then starts in its own namespaces with the same options. The worker
sees the executable, selected runtime libraries, a private read-only `/proc`,
and one read-only fixture mounted from a descriptor at `/input`. The inspection
tools are absent from worker jobs. Child processes start with an empty
environment.

The probe sends a fixed job directly to the worker. It checks that
`reordered.csv` and `pings.parquet` both produce cell `822d57fffffffff` with
two events, three input rows, two processed rows, one group, one output row
and the expected input digest. It also checks rejection of duplicate headers,
invalid coordinates and an attempt to read the original fixture by its host
path.

On 2027-01-01 these checks passed on Linux 6.18.58.1 WSL2 x86-64 with
Bubblewrap 0.9.0. On that host Bubblewrap's own network setup could not open
a routing socket. The probe uses `unshare` to create an empty network
namespace first and leaves loopback down. Other hosts may prohibit the
experiment entirely.

This checks a fixed set of operations. It does not test CLI publication,
concurrent input replacement, arbitrary socket operations or child process
trees. A read-only file can still change on the host, and proc mount metadata
can reveal backing paths. Captured output from the trusted worker has no
independent byte limit here. The probe adds no system call filter, CPU budget
or whole-process memory limit. See the
[remaining isolation gaps](../../docs/worker-lockdown.md#operating-system-isolation).
