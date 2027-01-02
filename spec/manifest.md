# The project manifest

Every GeoX project has one manifest named `geox.toml`. It names the project, binds datasets to files and requests a policy. The directory that holds it is the project directory. The [first-run manifest](../fixtures/first-run/geox.toml) is a complete example.

The file is TOML in UTF-8 and holds at most 1,048,576 bytes. GeoX rejects every key that this page does not list. Every listed key is required except `datasets`.

## Keys

| Key | TOML type | Accepted values |
|---|---|---|
| `project.name` | string | ASCII letters, digits, `_` and `-`, starting with a letter |
| `project.language` | string | `"0.1"` |
| `datasets.<name>.path` | string | a path inside one of the read roots |
| `datasets.<name>.format` | string | `"csv"` or `"parquet"` |
| `datasets.<name>.schema` | table | at least one field declaration, such as `lon = "Float64?"` |
| `policy.read_roots` | array of strings | paths inside the project directory |
| `policy.write_roots` | array of strings | paths inside the project directory |
| `policy.network` | boolean | either value |
| `policy.max_input_bytes` | integer | 1 to 9223372036854775807 |
| `policy.max_output_rows` | integer | 1 to 9223372036854775807 |
| `policy.timeout_ms` | integer | 1 to 9223372036854775807 |

Dataset and field names must be an `IDENT` of the [grammar](grammar.ebnf), because a program could not refer to any other name. Keywords such as `from` are therefore not allowed.

A scalar field type is `Bool`, `Int64`, `Float64`, `String` or `Timestamp<UTC,ms>`. A `?` after the type makes the field nullable. UTC timestamps use the [text interchange profile](rfc-utc-mobility.md). A Parquet dataset can also declare non-null `Point`, `Polygon` or `MultiPolygon` fields with a mandatory `<OGC:CRS84>` or `<EPSG:3857>` suffix under the [GeoParquet contract](vector.md).

## Inspect a declared schema

Run `geox schema pings --json` from the project directory to inspect the
declaration for `pings`. The command validates the whole manifest, including
path resolution and requested roots. It needs no program or worker, opens
no dataset and writes no files. Success grants no access and says nothing
about the presence, physical schema or values of a data file.

On success the report includes a [version 1 schema object](schemas/schema-v1.json).
Its `source` is `manifest`. It gives the selected `dataset`, its declared
`format` and its `fields` in declaration order. Each field has a `name`,
a `type` without a trailing `?`, a `nullable` flag and a `crs`. Geometry
types retain the declared CRS in the type string and give it separately
in `crs`. All other fields have `crs: null`, even fields named `lon` and
`lat`. Text output marks nullable fields with `?`.

Inspect only authorized metadata. Dataset and field names can be sensitive.
The command omits dataset paths, policy values and other dataset declarations.
An unknown dataset gives `GX-BIND-002`. Manifest errors retain their codes
and byte spans in `geox.toml` without quoting keys or values. Failures omit
the `schema` object and exit with 2.

## Paths

If `geox.toml` is a symbolic link, GeoX checks that its final target is inside the project directory before reading it. A link into a subdirectory does not change the project directory.

On Linux, loading a manifest (including for static checks) requires a
trusted `/proc/self/fd`. GeoX pins the project directory and manifest, then
verifies that the resolved path beneath that directory reaches the same
regular file without following further links. A target directly in the
project directory needs only a single directory entry check. A target in
a subdirectory also requires `openat2` and cannot cross a mount point.
GeoX reads through the verified descriptor. A failed check or unavailable
kernel facility gives `GX-MANIFEST-001`. Other platforms require a trusted,
stable directory tree during loading. On all platforms, concurrent writes
to the same file can yield a mix of revisions.

Paths are relative to the project directory. An absolute path and a path with a `..` component are always rejected. GeoX follows symbolic links and rejects a path that leads out of the project directory. A dataset path must also lead into one of the read roots after its links are followed.

A path may name something that does not exist. Loading a manifest never opens a dataset, so `check` and `plan` can run without the data. A path is rejected when the file system refuses to resolve it. This happens when a parent directory cannot be searched.

## Policy

The policy in a manifest is a request and permits nothing. The operator states a separate grant outside the manifest. For `geox run` the operator is the person who starts it, and the grant is the project directory without network access. For [`geox preview`](preview.md) the grant permits project reads with tighter resource limits, no writes and no network. A root may name an enclosing directory or an exact file; a write root may name a new output file. The policy in effect holds only paths allowed by both, the smaller of each pair of limits, and network access only when both allow it.

## Checks at open time

Loading a manifest cannot settle the points below. The code that opens a file must check them.

- Links and directories can change after loading. The path must be resolved again and the check must apply to the file that was opened.
- At execution, the dataset must be reachable through its originally declared path, and an applicable requested root must still resolve to the path authorized during manifest loading. Unused missing roots do not block a valid operation. A missing write root can authorize only the exact new output path. For an output, every component before the final filename must be traversable; a trailing separator cannot turn a file into a directory.
- The dataset path was checked against the requested roots. It must be checked against the granted roots, which can be narrower.
- Hard links and mount points look like ordinary files and directories here. Only isolation by the operating system can confine them.
- The file must exist, be a regular file, respect the size limit and match the declared format and schema.
- A path is one literal file name. An engine that expands characters such as `*` must be stopped from doing so.

## Errors

Each error exits with 2. It spans the key or value at fault in `geox.toml`. A missing key spans the name of the table that lacks it. There is no span when a whole top-level table is missing or when the file cannot be read.

| Code | Condition |
|---|---|
| GX-MANIFEST-001 | The manifest is missing, unreadable or too large, or its path leads outside the project directory. |
| GX-MANIFEST-002 | The file is not valid TOML in UTF-8. Repeated keys are included. |
| GX-MANIFEST-003 | A key is unknown. |
| GX-MANIFEST-004 | A required key is missing. |
| GX-MANIFEST-005 | A value has the wrong TOML type. |
| GX-MANIFEST-006 | The language version, dataset format or field type is unsupported, or a dataset schema is empty. An empty schema spans the `schema` key. |
| GX-MANIFEST-007 | A limit is out of range. |
| GX-MANIFEST-008 | A project, dataset or field name is not allowed. |
| GX-MANIFEST-009 | A path is malformed or not allowed. The `problem` field in `actual` says why. |

For a [file-backed spatial join](spatial-join.md#file-backed-zones), both
datasets require read authorization. The sum of their sealed sizes must
fit `max_input_bytes`. The right CSV is also limited to 1 MiB. Both worker
launches and exchanges share the effective deadline and reply byte limit.
