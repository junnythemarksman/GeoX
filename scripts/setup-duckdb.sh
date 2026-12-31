#!/bin/sh
# Downloads the DuckDB shared library that geox-worker links, checks its pinned
# SHA-256 and installs it outside the repository. See docs/adr/0002-duckdb-embedding.md.
set -eu
umask 022

version=2.0.1
archive=duckdb-shared-libs-linux-amd64.tar.gz
url="https://github.com/duckdb/duckdb/releases/download/v$version/$archive"
archive_sha256=e25502612fed533a243b61f23a2a574daad030e7e88906222a5f0ab30d06769e
library_sha256=8c21ed8e6016bda56658332f00cc3c36c9fe37950a18ce5fd25d963d848e2b8b

fail() {
    echo "setup-duckdb: $*" >&2
    exit 1
}

# matches FILE SHA256
matches() {
    [ -f "$1" ] && printf '%s  %s\n' "$2" "$1" | sha256sum -c - >/dev/null 2>&1
}

platform="$(uname -s) $(uname -m)"
[ "$platform" = "Linux x86_64" ] ||
    fail "only Linux x86-64 is supported, and this machine is $platform"
for tool in curl sha256sum tar gzip mktemp; do
    command -v "$tool" >/dev/null || fail "$tool is required"
done

deps=${GEOX_DEPS:-${HOME:?set HOME or GEOX_DEPS}/.cache/geox-deps}
case $deps in
/*) ;;
*) fail "GEOX_DEPS must be an absolute path" ;;
esac
target="$deps/v$version"

if matches "$target/libduckdb.so" "$library_sha256"; then
    echo "DuckDB $version is already installed in $target"
else
    mkdir -p "$deps"
    # The staging folder is on the same file system, so the final mv is atomic.
    staging=$(mktemp -d "$deps/.setup.XXXXXX")
    trap 'rm -rf "$staging"' EXIT
    trap 'exit 1' HUP INT TERM

    echo "Downloading $url"
    curl --fail --location --silent --show-error --proto '=https' --proto-redir '=https' \
        --retry 3 --connect-timeout 30 --output "$staging/$archive" "$url" ||
        fail "the download failed"
    matches "$staging/$archive" "$archive_sha256" ||
        fail "the SHA-256 of the archive does not match the pinned value, so nothing was installed"

    # Only the library is needed. The worker takes its declarations from libduckdb-sys.
    tar -xzf "$staging/$archive" -C "$staging" --no-same-owner libduckdb.so ||
        fail "the archive cannot be unpacked"
    matches "$staging/libduckdb.so" "$library_sha256" ||
        fail "the SHA-256 of libduckdb.so does not match the pinned value, so nothing was installed"
    chmod 644 "$staging/libduckdb.so"
    mkdir -p "$target"
    mv -f "$staging/libduckdb.so" "$target/libduckdb.so"
    echo "Installed DuckDB $version in $target"
fi

# The path is quoted for the shell that the command is pasted into.
quoted=$(printf '%s' "$target" | sed "s/'/'\\\\''/g")
echo "Build the worker from the root of the repository with"
echo "  GEOX_DUCKDB_LIB_DIR='$quoted' cargo build --locked -p geox-worker"
