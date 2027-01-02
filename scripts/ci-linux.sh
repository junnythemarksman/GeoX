#!/usr/bin/env bash
# Run one Linux CI job from an already provisioned checkout. See docs/ci.md.
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ $# != 1 || ( $1 != test && $1 != install ) ]]; then
    echo "usage: scripts/ci-linux.sh test|install" >&2
    exit 2
fi

unset GEOX_WORKER DUCKDB_LIB_DIR PYTHONOPTIMIZE
export RUSTC_WRAPPER="" PYTHONDONTWRITEBYTECODE=1 CARGO_NET_OFFLINE=true
export GEOX_DUCKDB_LIB_DIR="${GEOX_DUCKDB_LIB_DIR:-${GEOX_DEPS:-$HOME/.cache/geox-deps}/v2.0.1}"
scripts/setup-duckdb.sh --verify "$GEOX_DUCKDB_LIB_DIR/libduckdb.so"
for lib in libgeos.so.3.12.1 libgeos_c.so.1.18.1; do
    if [[ ! -r /lib/x86_64-linux-gnu/$lib ]]; then
        echo "Missing required GEOS library /lib/x86_64-linux-gnu/$lib" >&2
        exit 1
    fi
done

uname -srm
python3 --version
rust=$(python3 -c 'import tomllib; print(tomllib.load(open("rust-toolchain.toml", "rb"))["toolchain"]["channel"])')
export RUSTUP_TOOLCHAIN="$rust" RUSTUP_AUTO_INSTALL=0 RUSTC=rustc
version=$(rustc --version)
echo "$version"
if [[ $version != "rustc $rust "* ]]; then
    echo "Expected rustc $rust from rust-toolchain.toml" >&2
    exit 1
fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export CARGO_TARGET_DIR="$work/target"

if [[ $1 == test ]]; then
    cargo fmt --all -- --check
    cargo clippy --locked --offline --workspace --all-targets -- -D warnings
    cargo build --locked --offline --workspace
    cargo test --locked --offline --workspace
    python3 scripts/inventory-rust.py | cmp - docs/evidence/cargo-inventory-linux-x86_64.json
    python3 scripts/release-notices.py | cmp - docs/evidence/LICENSES-cargo.md
    python3 scripts/release-notices.py --assets | cmp - docs/evidence/source-assets.sha256
    cli="$CARGO_TARGET_DIR/debug/geox"
    python3 scripts/test_install_linux.py
    python3 scripts/test_resource_sampling.py
    python3 scripts/test_cgroup_preflight.py
    python3 scripts/test_volume_preflight.py
    python3 scripts/test_whole_job.py
    python3 scripts/test_whole_job_enforcement.py
    python3 scripts/test_aggregate_parent.py
    python3 scripts/test_trusted_launcher.py
    python3 scripts/test_trusted_launcher_extra.py
    python3 scripts/test_geox_bounded.py
    python3 scripts/test_geox_trusted.py
    python3 scripts/test_geox_preview_entry.py
    python3 -m unittest discover -s evals/agents
    python3 -m unittest discover -s spikes/worker-isolation
    python3 -m unittest discover -s fixtures/spatial-alpha
    python3 tests/support/snapshot_protocol.py "$CARGO_TARGET_DIR/debug/geox-worker"
    python3 fixtures/first-run/acceptance.py "$cli"
    python3 scripts/test-real-examples.py "$cli"
    python3 scripts/test-real-utc.py "$cli"
    python3 scripts/test-real-spatial-edges.py "$cli"
    python3 scripts/test-float-oracle.py "$cli"
    python3 scripts/test-order-oracle.py "$cli"
    python3 scripts/test_affected.py "$cli"
    python3 benchmarks/test_first_run.py "$cli"
    python3 benchmarks/test_weather.py "$cli"
    python3 evals/agents/score.py "$cli" --smoke
else
    python3 -c 'import pyarrow; assert pyarrow.__version__ == "23.0.0", "expected PyArrow 23.0.0"'
    # The installer also runs the bundled first-run suite under a temporary HOME.
    python3 scripts/install-linux.py --with-geos "$work/installed"
    # The internal engine tests below do not establish bounded-entry execution.
    cli="$work/installed/libexec/geox/geox"
    python3 scripts/ci-schemas.py "$work/installed" "$cli"
    python3 fixtures/mobility-utc/verify.py
    python3 fixtures/mobility-utc/acceptance.py "$cli"
    python3 scripts/test-real-utc.py "$cli" --parquet
    python3 scripts/test-float-oracle.py "$cli" --parquet
    python3 scripts/test-order-oracle.py "$cli" --parquet
    python3 scripts/test-resource-limits.py "$cli"
    python3 fixtures/spatial-alpha/verify.py --system --geox "$cli" | tee "$work/reference.log"
    # The standalone reference runner allows unavailable system comparisons.
    if ! grep -q '^PROJ .* passed\.$' "$work/reference.log" ||
       ! grep -q '^GEOS .* passed\.$' "$work/reference.log"; then
        echo "CI requires both PROJ and GEOS reference checks" >&2
        exit 1
    fi
    for check in random_projection vector check_join check_polygons check_area differential_area stress_area; do
        python3 "fixtures/spatial-alpha/$check.py" "$cli"
    done
fi
