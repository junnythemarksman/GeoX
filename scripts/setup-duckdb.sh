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
    [ -f "$1" ] && actual=$(sha256sum < "$1") && [ "${actual%% *}" = "$2" ]
}

platform="$(uname -s) $(uname -m)"
[ "$platform" = "Linux x86_64" ] ||
    fail "only Linux x86-64 is supported, and this machine is $platform"
if [ "$#" -ne 0 ]; then
    [ "$#" -eq 2 ] && [ "$1" = "--verify" ] ||
        fail "usage: setup-duckdb.sh [--verify /path/to/libduckdb.so]"
    command -v sha256sum >/dev/null || fail "sha256sum is required"
    matches "$2" "$library_sha256" || fail "expected the pinned DuckDB $version library"
    echo "Verified DuckDB $version in $2"
    exit 0
fi
for tool in curl sha256sum tar gzip mktemp ln; do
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
    if [ -e "$target/libduckdb.so" ] || [ -L "$target/libduckdb.so" ] ||
        [ -L "$target" ] || { [ -e "$target" ] && [ ! -d "$target" ]; }; then
        fail "refusing to replace an existing cache entry in $target; inspect it or choose a fresh GEOX_DEPS"
    fi
    mkdir -p "$deps"
    # The staging folder is on the same filesystem for atomic publication.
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
    # A concurrent setup may have published the same library in the meantime.
    ln -T "$staging/libduckdb.so" "$target/libduckdb.so" ||
        matches "$target/libduckdb.so" "$library_sha256" ||
        fail "could not publish the library without replacing a cache entry"
    echo "Installed DuckDB $version in $target"
fi

# The path is quoted for the shell that the command is pasted into.
quoted=$(printf '%s' "$target" | sed "s/'/'\\\\''/g")
echo "Build the worker from the root of the repository with"
printf "  GEOX_DUCKDB_LIB_DIR='%s' cargo build --locked -p geox-worker\n" "$quoted"
