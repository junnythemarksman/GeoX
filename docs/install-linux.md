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

Omit `--with-geos` to test only the core profile. Polygon inputs and spatial
joins still require GEOS. The installer copies DuckDB 2.0.1 into `lib`,
verifies its pinned SHA-256 and builds both programs with Cargo's locked,
offline release profile in a temporary target directory. The worker loader and
CLI sandbox record that absolute library location. Moving the installation
requires a new build. A failed install removes the new directory during normal
error handling. Inspect any partial directory after an abrupt interruption
before trying a fresh path.

## Check the installed toolchain

The installer launches the CLI with a temporary home and a minimal environment.
It compares the bundled skill with the installed Markdown and checks that
the guide names the CLI's compiler, language, diagnostics and IR versions.
It searches and displays the offline H3 reference, checks formatting,
and requires `GX-RUN-002` with the installed DuckDB copy temporarily absent.
It then runs the first-run CSV and Parquet acceptance suite, including preview,
execution, plan hashes, pinned versions and rejection cases. The optional
GEOS check joins two synthetic events to a projected polygon.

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
  python3 -I share/geox/fixtures/first-run/acceptance.py "$prefix/bin/geox"
)
```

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
