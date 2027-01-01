# Linux verification

The [GitHub Actions workflow](../.github/workflows/ci.yml) runs two
independent jobs on Ubuntu 24.04 x86-64 for pushes, pull requests and manual
dispatches. Each checks out the requested revision with read-only repository
access and no persisted Git credentials. Both jobs require the
[Linux sandbox and output filesystem](worker-lockdown.md) and
[system GEOS 3.12.1](../spec/spatial-join.md#runtime-and-verification).
Missing sandbox support fails verification. Keep the failed run and its
kernel version when investigating a runner image change.

| Job | Required checks |
| --- | --- |
| `test` | Rust formatting, Clippy with warnings denied, locked workspace build and full tests including incremental parity, H3 vectors and the production sandbox. Installer refusals, protocol and sealed-copy tests, first-run acceptance, [affected-preview parity](../spec/incremental.md#first-run-preview-tests), benchmark harness tests, spatial and isolation probe unit tests, [evaluation tests and scripted controls](../evals/agents/README.md). |
| `install` | Fresh [release installation](install-linux.md) with GEOS, bundled skill and offline docs, CSV and Parquet quickstart, installed JSON schemas and sample reports. [UTC](../fixtures/mobility-utc/README.md) and [spatial](../fixtures/spatial-alpha/README.md) conformance against the installed pair, including PROJ, GEOS, vector formats, joins and polygon area. |

## Repeat on a prepared host

Use a trusted checkout and the [installation prerequisites](install-linux.md).
The workflow lists Ubuntu package names. For the install job, use Ubuntu's
Python 3.12 with GDAL, NumPy, jsonschema and mpmath available through system
packages. The wheel hash in [ci-requirements.txt](../scripts/ci-requirements.txt)
matches the [PyArrow 23.0.0 Linux x86-64 wheel](https://pypi.org/project/pyarrow/23.0.0/#files).
From the root, prepare dependencies once with network access.

```sh
rustup show active-toolchain
cargo fetch --locked --target x86_64-unknown-linux-gnu
scripts/setup-duckdb.sh
venv=$(mktemp -d)
/usr/bin/python3 -m venv --system-site-packages "$venv"
"$venv/bin/python3" -m pip install --only-binary=:all: --require-hashes -r scripts/ci-requirements.txt
```

With the same caches and virtual environment, repeat the jobs offline.
Set `GEOX_DUCKDB_LIB_DIR` to the absolute directory containing the pinned
library if using a separate cache.

```sh
PATH="$venv/bin:$PATH" scripts/ci-linux.sh test
PATH="$venv/bin:$PATH" scripts/ci-linux.sh install
```

The [runner](../scripts/ci-linux.sh) uses temporary build and installation
directories, verifies DuckDB and the compiler version, clears worker overrides,
and disables Cargo network access and rustup auto-installation. It assumes
a trusted build environment and does not isolate build scripts from the
network. Host repositories and runner images can change. Record
the revision, runner image, package versions and both job results for any
candidate. A local replay covers the current host only. The workflow
publishes no artifacts and does not perform the [release rights and history
review](m4-rights-review.md), the optional [namespace experiment](../spikes/worker-isolation/README.md)
or model trials. See the [M4 record](m4-progress.md) for remaining gates.
