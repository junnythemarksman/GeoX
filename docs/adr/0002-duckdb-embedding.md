# ADR 0002. How GeoX embeds DuckDB

- Status is Proposed.
- Date is 2027-01-01.
- Issue is GX-014, with input to GX-015 and GX-016.

## Context

GeoX runs its plans on a local DuckDB engine. The compiler is written in Rust, so it needs a binding to DuckDB and an H3 function that DuckDB can call. The owner wants compiled build output kept to a minimum. The roadmap also asks for offline runs, explicit extension loading and a process that can be stopped at a deadline.

The [Rust spike](../../spikes/duckdb-rs/README.md) ran the first-run fixtures on Linux x86-64 with DuckDB 2.0.1. The [earlier Python spike](../../spikes/duckdb-h3/README.md) used DuckDB 1.4.3. The 1.4 line reached its end of life on 2026-11-17 and the 1.5 line ends in March 2027. The 2.0 line is a long-term support release that runs until October 2027 ([release calendar](https://duckdb.org/release_calendar), read 2027-01-01).

## Decision

1. Pin DuckDB 2.0.1 and link the shared library from the official release. Do not use the `bundled` feature.
2. Call the C API through `libduckdb-sys` 1.20001.0 with its default features off. Write a thin safe layer in GeoX and do not depend on the `duckdb` crate.
3. Compute H3 cells with `h3o` 0.12.0, registered as a DuckDB scalar function. GeoX checks the coordinate range before it calls `h3o`.
4. Put the engine in a separate worker program that `geox run` starts. The `geox` program itself does not link DuckDB, so `check`, `fmt`, `docs` and `plan` work without the library.
5. Download the library and the Spatial extension once, in an explicit setup step that checks a pinned SHA-256. No GeoX command downloads anything during a run.

The spike tested points 1 to 3. Points 4 and 5 are design choices that follow from its results and still have to be built.

## Alternatives for the binding

Each row is a clean build of the same fixture query with `debug = 0` and `incremental = false`. The machine has 20 logical CPUs and Rust 1.95.0. The sccache wrapper was active but told to recompile everything, and another build ran on the machine for part of the time. The build times are therefore approximate.

| Route | `target/` | Binary | Clean build |
| --- | ---: | ---: | ---: |
| `libduckdb-sys` only, shared library (proposed) | 93 MiB | 1.1 MB | 8 s |
| `duckdb` crate, shared library | 407 MiB | 7.7 MB | 34 s |
| `duckdb` crate with `DUCKDB_LIB_DIR` set | 502 MiB | 7.7 MB | 34 s |
| `duckdb` crate with its default download | 687 MiB | 7.7 MB | 42 s |
| `duckdb` crate with `bundled`, `parquet` and `json` | 2,810 MiB | 178 MB | 229 s |

The current GeoX crate builds to 48 MiB. The last three rows were built with the `std` feature of `h3o`, which adds about 3 MiB. A release build of the proposed route gives a 0.62 MB binary.

Three findings explain the table.

- The `duckdb` crate always compiles Arrow. Arrow makes up most of its output, although GeoX reads only a few plain columns.
- `libduckdb-sys` copies the 92 MiB library into `target/` when `DUCKDB_LIB_DIR` is set. The spike avoids the copy by passing the folder to the linker from its own build script.
- The default `download-lib` feature fetches the library during the build. The [published build script](https://docs.rs/crate/libduckdb-sys/1.20001.0/source/build_linked.rs) has no checksum step, so this feature must stay off.

Two other routes were not built. The release also offers static libraries, which would give one self-contained program. The main archive alone is 127 MB, so every linked program and test would grow. Running the DuckDB command-line client as a child process needs no binding, but the DuckDB documentation [advises against embedding it](https://duckdb.org/docs/2.0/operations_manual/securing_duckdb/embedding_duckdb.html).

## Alternatives for H3

| Property | `h3o` 0.12.0 | H3 C library through `h3ron-h3-sys` 0.17.0 | Community `h3` extension 2.0.1 |
| --- | --- | --- | --- |
| Fixture results | All four match | All four match | All four match |
| Latitude 91 | Rejected by the GeoX check | Rejected by the GeoX check | Accepted, and returns a cell |
| Available for DuckDB 2.0.1 | Independent of the engine version | Independent of the engine version | Yes, on Linux x86-64, macOS arm64 and Windows x86-64 |
| Extra download at setup | None | None | 0.16 MB, through `INSTALL` |
| Needs a C compiler | No | Yes | No |
| License | BSD-3-Clause | MIT for the binding and Apache-2.0 for H3 | Apache-2.0 |
| Time for 1,000,008 rows | 368 ms | 586 ms | 340 ms |

The three implementations gave the same cell for 1,000,008 points at every resolution from 0 to 15. The points cover the sphere and include the poles, the antimeridian and the origin. The times are the best of five release runs at resolution 9 with four threads.

The H3 project publishes a C library and [lists its Rust bindings](https://h3geo.org/docs/community/bindings) as community projects. None of them is official, and that page describes `h3o` as a translation and not a binding. The binding tested here carries H3 4.1.0, and its [repository is archived](https://github.com/nmandery/h3ron). The `libh3` crate is newer, but its default build downloads H3 and needs CMake and libclang, so it was not built.

The community extension is built from H3 4.6.0 and works offline once installed. It has two drawbacks for GeoX. It accepts coordinates outside the valid range, so it still needs a guard. It also requires community extensions to be allowed, which opens the engine to other third-party code.

`h3o` is still below version 1.0. No stable Rust alternative was found, so its version is pinned exactly and the fixtures guard each upgrade.

## Setup and offline use

| File | Download | Unpacked | SHA-256 of the download |
| --- | ---: | ---: | --- |
| [duckdb-shared-libs-linux-amd64.tar.gz](https://github.com/duckdb/duckdb/releases/download/v2.0.1/duckdb-shared-libs-linux-amd64.tar.gz) | 28.2 MB | 96.5 MB | `e25502612fed533a243b61f23a2a574daad030e7e88906222a5f0ab30d06769e` |
| [spatial.duckdb_extension.gz](https://extensions.duckdb.org/v2.0.1/linux_amd64/spatial.duckdb_extension.gz) | 34.6 MB | 104.1 MB | `c2f678919317fdbd1ed9e4b2c069542a1867cc7c200d3120da531ebe7261ef47` |

The unpacked sizes count only `libduckdb.so` and the extension. `libduckdb.so` has the SHA-256 `8c21ed8e6016bda56658332f00cc3c36c9fe37950a18ce5fd25d963d848e2b8b`. The archive hash matches the digest that GitHub shows for the release. That comparison detects a damaged download, but it cannot detect a compromised release because both come from the same place. GitHub holds no build attestation for the archive. DuckDB itself checks the signature of each extension when it loads.

The two files and the Rust crates are the only downloads. After that, the build works with `--offline` and the programs run without a network. CSV, Parquet and JSON support is already inside the shared library.

A user would get the files in one of two ways. A release archive can hold the worker beside `libduckdb.so`, or a setup command can download both files and check their hashes. Either way the worker needs a relative library path, which the spike did not test. The spike stores an absolute path in the binary.

## Security settings tried

The spike first ran the main read and write attempts on an unlocked engine, where all of them worked. It then repeated them after the lockdown and added the HTTPS, `INSTALL`, `LOAD` and symbolic link attempts. The [DuckDB security guide](https://duckdb.org/docs/2.0/operations_manual/securing_duckdb/overview.html) says that these settings do not replace a sandbox.

| Setting | Result |
| --- | --- |
| `autoinstall_known_extensions` and `autoload_known_extensions` set to false | Accepted at startup. Without the Spatial file, `LOAD spatial` failed and nothing was downloaded. |
| Extension signatures, on by default | Worked. A Spatial file with one changed byte was refused. |
| `allow_community_extensions = false` | Worked. The installed H3 extension was refused, and Spatial still loaded. |
| `allowed_paths` and `allowed_directories` with `enable_external_access = false` | Worked for reads. The listed file opened, and other files, `/etc/passwd`, file listing, HTTPS, `ATTACH`, `INSTALL`, `LOAD` and Spatial's `ST_Read` were refused. A symbolic link that left the allowed folder was refused too. |
| The same settings against writes | **Did not protect the input.** `COPY` with `USE_TMP_FILE false` overwrote the allowed file. |
| `disabled_filesystems = 'LocalFileSystem'` after copying the input into a table | Worked. The query ran, and reading or overwriting the input was refused. |
| `lock_configuration = true` | Worked. Later `SET` statements were refused. |
| `memory_limit = '1GB'` with an empty `temp_directory` | Worked. A large query stopped with an out-of-memory error. |
| Interrupt from another thread | Worked. A query set to stop after 500 ms ended after 501 ms. |

Paths can be bound as parameters in `SET allowed_paths = [?]`, so no path has to be written into SQL.

## Consequences

- Build output stays small. The proposed route adds about 230 lines of Rust that call C functions in `unsafe` blocks, and GeoX has to review and test that code. The `duckdb` crate would supply it ready-made, at about four times the build output.
- A panic inside the H3 callback would abort the worker, because the thin layer does not catch it. The callback must stay free of panics or catch them itself.
- A program linked to DuckDB does not start when the library is missing, and exits with status 127 before `main`. GeoX can only report this as a diagnostic if a separate worker holds the link.
- The worker should copy the authorized input into a table, disable the local filesystem, lock the configuration and only then run the plan. The parent process should write the output file.
- Operating-system isolation is still needed before GeoX may claim to run hostile programs safely.
- DuckDB renames a repeated CSV column without an error. GeoX has to check the header itself for `GX-SCHEMA-001`.
- An upgrade changes the engine, the binding, the Spatial file and their hashes together. DuckDB 2.0.2 is planned for 2027-01-13 according to the release calendar.

## Verification

- Both Rust programs matched the expected JSON for `pings.csv`, `reordered.csv`, `pings.parquet` and `multi-cell.csv` at resolution 2. The file path and the resolution were bound as parameters.
- Swapped axes gave `822c07fffffffff`, the same value as in the Python spike. The input with latitude 91 was rejected.
- The fixture and security commands passed in a Linux network namespace that had no network.
- The spike README was replayed from an empty dependency folder.

The spike did not test macOS, Windows, musl or a clean machine. The release and the extension servers list files for macOS arm64 and Windows x86-64, but nobody has run them for GeoX. The licenses of code compiled into `libduckdb.so` and Spatial need a review before GeoX redistributes either file.
