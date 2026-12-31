# DuckDB from Rust

This spike tests how a Rust program can embed DuckDB with little build output.
It supports [ADR 0002](../../docs/adr/0002-duckdb-embedding.md), which holds
the measurements and the decision. The spike reads only the synthetic
[first-run fixtures](../../fixtures/first-run/README.md) and is not part of the
GeoX crate.

Two separate crates run the same fixture query.

- `sys-only/` calls the DuckDB C API through `libduckdb-sys`. The ADR proposes
  this route.
- The crate in this folder uses the `duckdb` crate. It also holds the H3
  comparison and the security attempts.

## One-time download on Linux x86-64

Choose a folder outside the repository. The two files take 63 MB to download
and 201 MB unpacked.

```sh
export GEOX_DEPS="$HOME/.cache/geox-deps"
export GEOX_DUCKDB_LIB_DIR="$GEOX_DEPS/v2.0.1"
export GEOX_EXTENSIONS="$GEOX_DEPS/ext"
mkdir -p "$GEOX_DEPS/dl" "$GEOX_DUCKDB_LIB_DIR" "$GEOX_EXTENSIONS/v2.0.1/linux_amd64"

curl -fL -o "$GEOX_DEPS/dl/duckdb.tar.gz" \
  https://github.com/duckdb/duckdb/releases/download/v2.0.1/duckdb-shared-libs-linux-amd64.tar.gz
curl -fL -o "$GEOX_DEPS/dl/spatial.gz" \
  https://extensions.duckdb.org/v2.0.1/linux_amd64/spatial.duckdb_extension.gz

(cd "$GEOX_DEPS/dl" && sha256sum -c - <<'SUMS'
e25502612fed533a243b61f23a2a574daad030e7e88906222a5f0ab30d06769e  duckdb.tar.gz
c2f678919317fdbd1ed9e4b2c069542a1867cc7c200d3120da531ebe7261ef47  spatial.gz
SUMS
) || echo "STOP: a checksum does not match"

tar xzf "$GEOX_DEPS/dl/duckdb.tar.gz" -C "$GEOX_DUCKDB_LIB_DIR" --no-same-owner
gzip -dc "$GEOX_DEPS/dl/spatial.gz" \
  > "$GEOX_EXTENSIONS/v2.0.1/linux_amd64/spatial.duckdb_extension"
```

DuckDB may rebuild an extension for the same engine version. A changed Spatial
checksum then needs a review and a new pin.

## Build and run

Run these commands from `spikes/duckdb-rs`. The first `cargo fetch` needs the
network. Every later command works offline.

```sh
(cd sys-only && cargo fetch --locked)
cargo fetch --locked

# The proposed route.
(cd sys-only && cargo build --locked --offline)
sys-only/target/debug/geox-duckdb-sys-probe "$GEOX_EXTENSIONS" ../../fixtures/first-run

# The duckdb crate, with the H3 C library added for comparison.
cargo build --locked --offline --features h3c
target/debug/geox-duckdb-probe fixtures "$GEOX_EXTENSIONS" ../../fixtures/first-run
target/debug/geox-duckdb-probe security "$GEOX_EXTENSIONS" ../../fixtures/first-run
```

Each program exits nonzero when a fixture result differs from its expected
JSON. The `security` command prints what each attempt did, so read its output.
Its control step reads `/etc/passwd` and lists `/etc` but prints only whether
that worked.

## Compare with the community H3 extension

DuckDB must install this extension itself, because 2.0.1 refuses a copy without
the `.info` file that `INSTALL` writes. The `install-h3` command downloads
third-party code and is the only command here that uses the network.

```sh
cargo build --release --locked --offline --features h3c
target/release/geox-duckdb-probe install-h3 "$GEOX_EXTENSIONS" ../../fixtures/first-run
target/release/geox-duckdb-probe compare "$GEOX_EXTENSIONS" ../../fixtures/first-run
```

## Measure and clean

`SCCACHE_RECACHE=1` makes sccache compile everything again and has no effect
without sccache.

```sh
cd sys-only
cargo clean && time SCCACHE_RECACHE=1 cargo build --locked --offline
du -sm target
cargo clean && cd .. && cargo clean
```
