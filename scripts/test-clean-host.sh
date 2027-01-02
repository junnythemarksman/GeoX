#!/usr/bin/env bash
# Exercise a Linux installation in two disposable filesystems.
# This shares the host kernel and system tools. See docs/m4-clean-host.md.
set -euo pipefail
cd "$(dirname "$0")/.."
if (( $# )); then
    echo "usage: scripts/test-clean-host.sh" >&2
    exit 2
fi

library="${GEOX_DUCKDB_LIB_DIR:-${GEOX_DEPS:-$HOME/.cache/geox-deps}/v2.0.1}/libduckdb.so"
revision=$(git rev-parse --verify HEAD)
echo "Testing working tree based on $revision"
uname -srm
bwrap --version
work=$(mktemp -d /tmp/geox-clean.XXXXXXXX)
trap 'rm -rf "$work"' EXIT
mkdir "$work/source" "$work/install"
# Use working copies of build inputs, including new modules. Avoid local fixture outputs.
cp -a --parents -t "$work/source" Cargo.toml Cargo.lock LICENSE rust-toolchain.toml \
    THIRD_PARTY_NOTICES.md docs/evidence/{source-notice-draft,third-party-notice-draft,LICENSES-cargo,LICENSES-native}.md \
    docs/evidence/cargo-inventory-linux-x86_64.json docs/runtime-notices \
    worker/{Cargo.toml,build.rs,src} src scripts/{install-linux.py,setup-duckdb.sh} \
    scripts/{geox_preview_entry.py,geox_bounded.py,geox_trusted.py,volume_preflight.py} \
    scripts/{check_trusted_launcher.py,check_aggregate_parent.py} \
    skills/geox/SKILL.md spec docs/{install-linux,numerical-area,worker-lockdown}.md \
    fixtures/mobility-utc/main.geox
git ls-files -z fixtures/first-run | xargs -0 cp -a --parents -t "$work/source"
cd "$work/source"
if [[ -n $(find . ! -type d ! -type f -print -quit) ]]; then
    echo "Expected only directories and regular files in the source snapshot" >&2
    exit 1
fi
echo "SHA-256 of input file manifest"
find . -type f -print0 | LC_ALL=C sort -z | xargs -0 sha256sum | sha256sum
scripts/setup-duckdb.sh --verify "$library"
export RUSTUP_AUTO_INSTALL=0
toolchain=$(rustc --print sysroot)
rustc --version
cargo vendor --locked --offline --quiet "$work/vendor"
cat > "$work/config.toml" <<'CONFIG'
[source.crates-io]
replace-with = "vendored-sources"
[source.vendored-sources]
directory = "/vendor"
CONFIG

base=(
    bwrap --die-with-parent --unshare-user --unshare-pid --unshare-uts --unshare-ipc
    --clearenv --setenv HOME /home/test --setenv LANG C.UTF-8
    --dir /home/test --tmpfs /tmp --dev /dev --proc /proc
    --ro-bind /sys/fs/cgroup /sys/fs/cgroup
    --symlink usr/bin /bin --symlink usr/lib /lib --symlink usr/lib64 /lib64
)
# The build gets a fresh Cargo home with only the offline source replacement.
"${base[@]}" --ro-bind /usr /usr --symlink /usr/bin/gcc /etc/alternatives/cc \
    --ro-bind "$toolchain" /rust \
    --ro-bind "$work/source" /source --ro-bind "$work/vendor" /vendor \
    --ro-bind "$work/config.toml" /home/test/.cargo/config.toml \
    --ro-bind "$library" /cache/libduckdb.so --bind "$work/install" /install \
    --setenv PATH /rust/bin:/usr/bin:/bin --setenv GEOX_DUCKDB_LIB_DIR /cache \
    --chdir /source python3 -I scripts/install-linux.py --with-geos /install/geox

# An omitted license would leave a self-consistent checksum file.
for name in LICENSE THIRD_PARTY_NOTICES.md docs/evidence/* docs/runtime-notices/*; do
    license=$(sha256sum "$name")
    if ! grep -Fxq "${license%% *}  share/geox/$name" "$work/install/geox/SHA256SUMS"; then
        echo "Missing or mismatched $name in the installed checksums" >&2
        exit 1
    fi
done

# Run the installed quickstart again with just the core runtime and test tools.
# No checkout, Rust, build cache, system DuckDB or GEOS is mounted here.
runtime=()
for file in /usr/bin/{dash,sha256sum,python3.12} /usr/lib/python3.12 \
    /usr/lib64/ld-linux-x86-64.so.2 \
    /usr/lib/x86_64-linux-gnu/{libgcc_s.so.1,libstdc++.so.6,libc.so.6,libm.so.6,libdl.so.2,libpthread.so.0} \
    /usr/lib/x86_64-linux-gnu/{libcrypto.so.3,libexpat.so.1,libz.so.1}; do
    runtime+=(--ro-bind "$file" "$file")
done
"${base[@]}" "${runtime[@]}" --ro-bind "$work/install" /install \
    --symlink python3.12 /usr/bin/python3 \
    --setenv PATH /install/geox/bin:/usr/bin --chdir /install/geox dash -ec '
        sha256sum --check --quiet SHA256SUMS
        geox --version --json
        geox docs show h3
        python3.12 -I share/geox/fixtures/first-run/acceptance.py /install/geox/libexec/geox/geox
    '
echo "Isolated installation and internal core runtime passed; bounded execution needs separate verification"
