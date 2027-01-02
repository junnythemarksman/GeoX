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
| `test` | Rust formatting, Clippy with warnings denied, locked workspace build and full tests including incremental parity, H3 vectors and the production sandbox. Reproducible [Cargo license inventory](m4-rights-review.md#dependency-evidence), installer refusals, [resource sampling tests](../scripts/test_resource_sampling.py), protocol and sealed-copy tests, first-run acceptance, [open-data examples](../scripts/test-real-examples.py), [real UTC edges](../scripts/test-real-utc.py), [real spatial edges](../scripts/test-real-spatial-edges.py), [Float64 comparison](../scripts/test-float-oracle.py) and [ordering](../scripts/test-order-oracle.py) oracles, [affected-preview parity](../spec/incremental.md#first-run-preview-tests), [weather benchmark tests](../benchmarks/test_weather.py), spatial and isolation probe unit tests, [evaluation tests and scripted controls](../evals/agents/README.md). |
| `install` | Fresh [private installation](install-linux.md) with GEOS, bundled skill and offline docs. The internal unbounded engine runs the CSV and Parquet quickstart, report-schema checks, [UTC](../fixtures/mobility-utc/README.md), real-data UTC, Float64 comparison and ordering oracles, [resource-limit checks](../scripts/test-resource-limits.py), and [spatial](../fixtures/spatial-alpha/README.md) conformance. The installer separately verifies that the bounded entry point refuses an unverified project. This job does **not** verify a successful bounded run on a dedicated volume. |

The test job also compares the generated Cargo license texts and source
asset inventory with the checked-in notice evidence. The install job checks
the [installed file list](../scripts/ci-schemas.py) independently of the
installer's checksums and compares the scripts, skill, contracts, notices
and fixtures to their sources. The public command must return the installed
skill and protocol versions, expose searchable offline docs and leave
authorization unresolved in static review. The reviewed plan hash must
match the plan executed by the internal engine on the synthetic fixture.

The Codex collectors, guest launchers and evaluation probes are development
tools. They are excluded from the installed preview. A controlled probe
found a callable embedded JavaScript tool in the client used for the
[v3 trial](agent-usability-codex-v3.md). Those results are exploratory and
cannot qualify as a trial without native tools. The skill and static commands
do not launch a model or confine an external agent's other tools. Real-data
execution still requires human approval.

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

To check just the five open-data examples, run
`python3 scripts/test-real-examples.py target/debug/geox` from the repository
root with the matching worker beside the CLI. The runner uses Python 3.10+
and its standard library. It copies the bundled snapshots to temporary
directories and checks all eight programs and nine outputs. It verifies
hashes, counts, reference results and the reported network policy, then
compares each complete preview with its published rows. Row order matters
only for programs with a final sort. Existing outputs are left alone.
It uses the saved H3 results and skips the optional H3 C comparison.
GDAL, PyArrow and mpmath are only needed to rebuild the Natural Earth
references for these examples.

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
