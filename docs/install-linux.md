# Private Linux x86-64 installation

Build the CLI and worker together in a new, fixed directory. This workflow
is for trusted local testing. Redistribution, licensing and a public release
are pending review.

Use the [junnythemarksman/locyx repository](https://github.com/junnythemarksman/locyx)
for this project. The [Cargo registry](https://index.crates.io/ge/ox/geox)
and [PyPI](https://pypi.org/project/geox/) already have other projects
called `geox`. Neither `cargo install geox` nor `pip install geox` installs
this language.

The bundled agent skill is experimental. Review generated programs, data
bindings and requested access; use `locyx check` and inspect `locyx plan`, then
validate results against independent fixtures before authorizing real-data
use. Static checks do not prove that a program answers the intended question.

## Prepare once with network access

From a trusted source checkout on Ubuntu 24.04 x86-64, use rustup, a C linker,
Python 3.11 or newer, curl, tar, gzip, sed and GNU coreutils. Use Linux 6.3 or newer
with Landlock ABI 3, seccomp, procfs, cgroup v2 and a filesystem supporting
`O_TMPFILE` for test output. See [worker requirements](worker-lockdown.md).
The optional join check requires the system [GEOS runtime](../spec/spatial-join.md#runtime-and-verification).

The provisional bounded entry point also requires the following
for `run` and `preview`.

- Use `/usr/bin/python3`, `busctl`, Bubblewrap with working unprivileged user
  namespaces and a user systemd manager that supports transient slices,
  scopes and `DelegateSubgroup=client`.
  The target is Ubuntu 24.04 with systemd 255. The manager must delegate
  the cgroup v2 CPU, memory and PID controllers under the user's `app.slice`.
  The observer needs writable subgroup controls and `cgroup.kill`, plus
  readable peak and event counters.
- Run from the project mount root in **the same mount namespace as the
  user service**. A matching pathname or directory inode alone is insufficient.
  Provision a dedicated, writable ext4 filesystem with an internal journal
  on a device of at most 1 GiB. Keep the volume stable and exclusive, with
  no nested or aliased mounts.
- Use a host core-dump configuration without a pipe or socket handler.
  A piped Apport handler causes refusal even with a zero core size limit.
  Check `cat /proc/sys/kernel/core_pattern` before planning an installation.
  The installer does not provision storage or change host settings.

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
prefix="$HOME/locyx-preview"
python3 scripts/install-linux.py --with-geos "$prefix"
```

The default private installation puts the proposed bounded preview entry point at
`bin/locyx` and retains `bin/geox` as a compatibility alias. Its `run` and `preview` commands require the bounded supervisor;
unavailable controls fail closed without an unbounded retry. Other commands
use the installed compiler directly. The matching internal CLI and worker
are under `libexec/geox`; invoking that CLI directly bypasses the bounded
entry point and is outside the proposed preview workflow. This is a
trusted-local profile, not a hostile-user security boundary. The profile is
still under review and is not an approved public release.

Each bounded job starts a fresh user slice. The trusted manager enters a
scope in that slice, verifies the aggregate limits and replaces its Python
process image before opening the project. The manager then starts a separate
service under the same slice. Its admission client parses
the job options and checks the private engine, worker and library paths.
The client starts an observer in a sibling subgroup. The observer checks
the project volume, launches the workload in a third subgroup and validates
the reply. The workload contains Bubblewrap, the internal CLI and its worker.
The trusted manager verifies the service identity, limits, membership and
accounting before workload launch and checks the empty workload again before
allowing the observer to remove it.

| Scope | Memory maximum | Task maximum | Swap | CPU bandwidth |
| --- | ---: | ---: | ---: | --- |
| Shared slice including the manager scope and execution service | 512 MiB | 64 | 0 | One CPU |
| Manager scope including service commands and final report delivery | 512 MiB | 64 | 0 | One CPU |
| Parent service including all three subgroups | 512 MiB | 64 | 0 | One CPU |
| Workload within that parent | 448 MiB | 56 | 0 | One CPU |

The manager and the entire service share a single 512 MiB limit. Their
individual allowances do not add together. The manager scope requests a
75-second runtime limit and the service requests 45 seconds. CPU bandwidth
limits the rate of consumption. The project device
limit bounds live capacity. Neither sets a cumulative usage budget.

Source and output names must be relative to the project root and cannot
contain `..`. The service client can return a `GX-CLI-001` usage error
with exit 2 before starting an observer or workload. If the service is
unavailable, even malformed `run` or `preview` options can yield exit 125.
Bounded execution uses the installed worker and ignores
`GEOX_WORKER`. The bundled agent skill describes the internal CLI's worker
selection and reporting contract. Follow this installation guide when
executing its examples through `bin/locyx`.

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
If the supervisor exits 125, execution, cleanup or report delivery is
unconfirmed. Discard any report and inspect the output destination before
retrying because publication may have completed. The entry point attempts
to warn on stderr. Even with `--json` the report can be missing or incomplete.
Report delivery has a five-second limit, so a slow or blocked reader
can cause this outcome after publication. The launcher refuses to start a
bounded job if its alarm timer is already in use or blocked. Uninterruptible
kernel waits may exceed the deadline.

The initial launcher selects the command, checks installed helper paths and
requests the scope through `busctl`. This bootstrap runs outside the job
budget. The scoped manager pins the project directory, submits the service
and allows 55 seconds for the service exchange. It buffers up to 8 MiB of
report data plus framing and forwards the report only after successful
service exit and confirmed service cgroup removal. The manager, `systemd-run`,
`systemctl` and report relay share the aggregate cap. The OS service manager,
caller-side redirection, host logs and backing storage overhead are external.
The [resource review](m4-whole-job-resources.md) records the verification scope.

The installed `share/geox` directory contains `LICENSE`,
[third-party notices](../THIRD_PARTY_NOTICES.md), `versions.json`, the Rust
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
