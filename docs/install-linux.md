# Private Linux x86-64 installation

Build the CLI and worker together in a new, fixed directory. This workflow
is for trusted local testing. Redistribution, licensing and a public release
are pending review.

The bundled agent skill is experimental. Review generated programs, data
bindings and requested access; use `geox check` and inspect `geox plan`, then
validate results against independent fixtures before authorizing real-data
use. Static checks do not prove that a program answers the intended question.

## Prepare once with network access

From a trusted source checkout on Ubuntu 24.04 x86-64, use rustup, a C linker,
Python 3.11 or newer, curl, tar, gzip, sed and GNU coreutils. Use Linux 6.3 or newer
with Landlock ABI 3, seccomp, procfs, cgroup v2 and a filesystem supporting
`O_TMPFILE` for test output. See [worker requirements](worker-lockdown.md).
The optional join check requires the system [GEOS runtime](../spec/spatial-join.md#runtime-and-verification).
The bounded preview entry point also needs Python 3, Bubblewrap and a working
user systemd service. Execution requires a separately provisioned, dedicated
ext4 project filesystem with a device no larger than 1 GiB, and a non-piped
host core-dump configuration. The source checkout's whole-job review records
the experimental boundary and its unresolved tests.

```sh
rustup show active-toolchain
cargo fetch --locked --target x86_64-unknown-linux-gnu
scripts/setup-duckdb.sh
```

DuckDB setup reuses a verified copy in the cache. For a new download, the
cache filesystem must support hard links so setup can publish the verified
library without overwriting a file or link. If setup reports a conflict,
inspect the existing entry or export `GEOX_DEPS` with a fresh absolute cache
path and repeat setup. To verify an existing copy offline, run
`scripts/setup-duckdb.sh --verify /absolute/path/to/libduckdb.so`.

## Install offline

Use a new absolute path inside an existing directory you control. Keep the
checkout, toolchain, Cargo configuration, dependency caches, installed files,
their parent directories and system libraries trusted throughout installation
and use. Run as your own user. The installer refuses an existing prefix
including a symlink. Avoid colons, dollar signs and line breaks because the
path becomes a build directive and a loader search path.

```sh
export GEOX_DUCKDB_LIB_DIR="${GEOX_DEPS:-$HOME/.cache/geox-deps}/v2.0.1"
prefix="$HOME/geox-preview"
python3 scripts/install-linux.py --with-geos "$prefix"
```

The default private installation puts the proposed bounded preview entry point at
`bin/geox`. Its `run` and `preview` commands require the bounded supervisor;
unavailable controls fail closed without an unbounded retry. Other commands
use the installed compiler directly. The matching internal CLI and worker
are under `libexec/geox`; invoking that CLI directly bypasses the bounded
entry point and is outside the proposed preview workflow. This is a
trusted-local profile, not a hostile-user security boundary. The profile is
still under review and is not an approved public release.

The bounded profile uses a fixed 512 MiB service memory limit, zero swap,
one-CPU bandwidth, 64 tasks and a 45-second service lifetime. Its project
device must be at most 1 GiB. Source and output names must be relative to
the project root and cannot contain `..`. The installed matching worker is
used; `GEOX_WORKER` cannot select another worker for bounded execution.
These are live-capacity and CPU-bandwidth limits, not cumulative I/O or CPU
budgets.
The bundled agent skill describes the internal CLI's worker selection and
reporting contract; use this installation guide's bounded-entry differences
when executing its examples through `bin/geox`.

For compiler development only, the explicit `--developer-unbounded` option
installs the previous unsupervised command layout. It is not the bounded
preview and must not be used to claim whole-job resource limits.

Omit `--with-geos` to test only the core profile. Polygon inputs and spatial
joins still require GEOS. The installer copies DuckDB 2.0.1 into `lib`,
verifies its pinned SHA-256 and builds both programs with Cargo's locked,
offline release profile in a temporary target directory. The worker loader and
CLI sandbox record that absolute library location. Moving the installation
requires a new build. A failed install removes the new directory during normal
error handling. Inspect any partial directory after an abrupt interruption
before trying a fresh path.

## Check the installed toolchain

The installer launches the internal CLI with a temporary home and a minimal environment.
It compares the bundled skill with the installed Markdown and checks that
the guide names the CLI's compiler, language, diagnostics and IR versions.
It searches and displays the offline H3 reference, checks formatting,
and requires `GX-RUN-002` with the installed DuckDB copy temporarily absent.
It then runs the first-run CSV and Parquet acceptance suite, including preview,
execution, plan hashes, pinned versions and rejection cases. The optional
GEOS check joins two synthetic events to a projected polygon. The default
installation also checks that its public entry point refuses `run` and
`preview` on an unverified project directory. These checks do not verify a
successful bounded run on a dedicated volume.

From the same shell, check the installation and repeat the fixture test
without requiring the source checkout.

```sh
(
  set -e
  unset GEOX_WORKER GEOX_DUCKDB_LIB_DIR
  cd "$prefix"
  sha256sum --check --quiet SHA256SUMS
  bin/geox --version --json
  bin/geox docs show h3
  # Component verification only: this internal CLI is not bounded.
  python3 -I share/geox/fixtures/first-run/acceptance.py "$prefix/libexec/geox/geox"
)
```

To run a bounded job, provision and verify the supported project volume,
place the project at its mount root, and invoke `bin/geox` from that root.
If the supervisor exits 125, execution or cleanup is unconfirmed; inspect
the output destination before retrying because publication may have completed.
On this failure the entry point reports on stderr and may emit no JSON object
or only a partial report, even when `--json` was requested; discard partial
reports. Report delivery has a five-second limit, so a slow or blocked reader
can cause this outcome after publication. The launcher refuses to start a
bounded job if its alarm timer is already in use or blocked. Uninterruptible
kernel waits may exceed the deadline. The outer launcher, service manager
and any caller-side redirected report are outside the service's resource
limits. The current implementation is not yet release-approved.

The installed `share/geox` directory contains `LICENSE`, `versions.json`, the Rust
toolchain pin and Cargo lockfile, skill, contracts, schemas and synthetic
fixtures. Source references in those documents may point back to the checkout.
The local checksums help detect accidental changes. They do not authenticate
the build, verify dependencies at each launch or establish bit-for-bit
reproducibility. The sandbox trusts the installed binaries and libraries.
A fresh directory and temporary home on a prepared host cover only local
installation. The project owner confirmed a newly installed Ubuntu 24.04.5
x86-64 Hyper-V guest; its installation and fixture quickstart passed at commit
`6018099b2f13263227740b4e5b76c29cc9592962`. Review the eventual release
candidate and any changes to these instructions against that evidence.
