# First-run fixtures

`main.geox` counts synthetic events by H3 cell at resolution 2. The default
`geox.toml` binds `pings` to `pings.csv`. For each variant, use the same
schema and bind `pings` to the indicated file and format.

| Input | Rows | Filtered | Processed | Groups | Expected rows in order |
| --- | ---: | ---: | ---: | ---: | --- |
| `pings.csv` | 3 | 1 | 2 | 1 | [expected.json](expected.json) |
| `reordered.csv` | 3 | 1 | 2 | 1 | [expected.json](expected.json) |
| `pings.parquet` | 3 | 1 | 2 | 1 | [expected.json](expected.json) |
| `multi-cell.csv` | 4 | 1 | 3 | 2 | [multi-cell.expected.json](multi-cell.expected.json) |
| `multi-cell.parquet` | 4 | 1 | 3 | 2 | [multi-cell.expected.json](multi-cell.expected.json) |

The first three files encode the same events. The CSV with reversed
columns tests binding by name against Parquet's `lon,lat` order. Empty CSV
fields correspond to nulls. The multi-cell input starts with the cell
that sorts last and includes two distinct points in that cell.

## Independent reference

The [H3 indexing example](https://h3geo.org/docs/api/indexing/#latlngtocell)
gives the first cell. All three lookups were checked with
[h3-js 4.1.0](https://www.npmjs.com/package/h3-js/v/4.1.0).
GeoX uses named longitude and latitude in degrees. The reference function
takes latitude first.

| Reference call | Cell |
| --- | --- |
| `latLngToCell(45, 40, 2)` | `822d57fffffffff` |
| `latLngToCell(-30, -15, 2)` | `82c1affffffffff` |
| `latLngToCell(-30.01, -15.01, 2)` | `82c1affffffffff` |

## Rejection cases

Use the default dataset for each invalid script and `main.geox` for each
invalid dataset. Each failure must leave any existing output intact.

| Fixture | Expected rejection |
| --- | --- |
| `invalid-syntax.geox` | `GX-PARSE-001` for the missing closing parenthesis in `h3` |
| `unknown-field.geox` | `GX-BIND-001` for undeclared `lng` |
| `invalid-resolution.geox` | `GX-TYPE-001` for resolution 16 |
| `nullable-input.geox` | `GX-TYPE-002` because `lon` can still be null |
| `duplicate-header.csv` | `GX-SCHEMA-001` for repeated `lon` |
| `pings.csv` or `pings.parquet` with `lon = "Float64"` | `GX-SCHEMA-002` for the missing longitude in the last row, even though the filter would discard it |
| `invalid-coordinate.csv` | `GX-DATA-001` for latitude 91 after two valid events |
| `invalid-coordinate.parquet` | `GX-DATA-001` for the same late invalid latitude with reversed columns |

## Running the cases

From the repository root, run `python3 fixtures/first-run/acceptance.py target/debug/geox` with the matching worker built. The runner uses the Python standard library and a temporary project. It checks ordered records and counts at the exact input byte and output row limits, then lowers each limit by one for the two-cell files. It also tests filtered null pairs, non-finite and malformed values, a truncated Parquet footer and an output link outside the write root. On failure it checks the output directory for changes, including leftover staging files.

For each successful run, the runner recomputes the source, input and output digests from the files. It checks the run report against `geox plan`, the requested limits and the pinned engine and worker protocol versions.

The runner also creates temporary GeoX programs to exercise SQL parameter binding through both preview and run. One returns the row with a missing longitude alongside signed zero, numeric limits, booleans, Unicode text and a cell computed from literal coordinates. Another uses strings containing SQL punctuation and filters groups after counting. The two-cell input must yield three processed events, two groups and one output row in both CSV and Parquet.

`multi-cell.parquet` and `invalid-coordinate.parquet` were generated with PyArrow 23.0.0. Each uses the rows of the matching CSV in order, with nullable double columns `lat,lon` and no compression.
