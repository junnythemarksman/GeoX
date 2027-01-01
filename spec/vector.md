# Point interchange

The spatial alpha reads and writes a subset of [GeoParquet 1.1.0](https://geoparquet.org/releases/v1.1.0/)
and writes [RFC 7946 GeoJSON](https://www.rfc-editor.org/rfc/rfc7946.html)
Point features. GeoJSON input, nullable geometries,
other geometry kinds, Z, M, epochs and spherical edges are unsupported.

## Read a point column

Add a dataset to the [manifest](manifest.md) within an authorized read root.

```toml
[datasets.observations]
path = "observations.parquet"
format = "parquet"

[datasets.observations.schema]
id = "Int64"
position = "Point<OGC:CRS84>"
```

```geox
from observations
|> derive cell = h3(position, resolution: 2)
|> select id, position, cell
```

Static checking and planning use the declaration alone. At execution the
worker checks the sealed snapshot. Declaring any point requires exactly one
UTF-8 `geo` metadata entry of at most 1 MiB. JSON keys must be unique.
The minimal matching metadata for this example is

```json
{
  "version": "1.1.0",
  "primary_column": "position",
  "columns": {"position": {"encoding": "WKB", "geometry_types": ["Point"]}}
}
```

* The primary column must belong to `columns`. Declare every geometry column
  with its exact name and type. An optional `creator` object carries string
  `library` and `version` fields. Other root keys are unsupported. Ordinary
  scalar-only scans continue to ignore undeclared columns.
* Each geometry column must be a top-level, unannotated Parquet BYTE_ARRAY,
  required or optional. Every value must be a non-null 21-byte WKB Point
  in little or big endian order. The worker checks all rows even if a filter,
  projection, aggregation or preview would hide an invalid value.
* Column metadata requires `encoding` and `geometry_types` exactly as above.
  The only additional keys accepted are `crs`, `edges` (default and sole
  value `planar`) and `bbox`. A bounding box must be four in-domain numbers
  in increasing or equal x and y order. GeoX does a full scan and neither
  uses the box for pruning nor certifies its tightness.
* An omitted `crs` means OGC:CRS84. Explicit null, a string identifier,
  EPSG:4326 and plain WKB without GeoParquet metadata fail. For explicit
  CRS declarations GeoX compares the complete parsed PROJJSON object
  to [OGC:CRS84](../worker/src/input/crs/crs84.json) or
  [EPSG:3857](../worker/src/input/crs/epsg3857.json). These definitions
  come from `projinfo OGC:CRS84 -o PROJJSON -q` and
  `projinfo EPSG:3857 -o PROJJSON -q` using PROJ 9.4.0. Equivalent definitions
  with different members or numeric representations can be rejected.
  The resolved type must equal the manifest declaration.
* Coordinates are finite x then y. `Point<OGC:CRS84>` means longitude then
  latitude in degrees, including ±180 and ±90 respectively.
  `Point<EPSG:3857>` means easting then northing in projected metres, within
  the [square map extent](spatial-alpha.md). There is no axis inference or
  implicit transformation.

Schema and metadata mismatches, including null points, give `GX-SCHEMA-002`.
Malformed WKB and invalid coordinates give `GX-DATA-001`. For input geometry
errors, `expected` records the WKB byte length and each declared point
column's XY bounds and units. Errors in a separate `point()` call retain
the geographic longitude and latitude ranges. A failed run publishes nothing.

## Export GeoJSON

```sh
geox run main.geox --output out/observations.geojson --json
```

A `.geojson` extension (ASCII case insensitive) selects a FeatureCollection.
The result must have exactly one geometry column of type `Point<OGC:CRS84>`.
For a projected point, explicitly derive `inverse_web_mercator(position)`
and select the geographic result without the projected column. Missing,
multiple, projected or boundary geometries give `GX-RUN-006` even when
there are no rows. No polygon, polar cap or antimeridian path is inferred
from individual points.

Every output row yields one Feature with coordinates `[longitude, latitude]`.
The remaining columns become properties under their original names, including
nulls. Feature order follows result order, which can be unspecified. The
[run report](run.md) records `geojson`, the logical output schema, feature
count and the byte length and digest of the exact published file. Preview
continues to return ordinary records.

## Export GeoParquet

```sh
geox run main.geox --output out/observations.parquet --json
```

The `.parquet` and `.geoparquet` extensions (ASCII case insensitive)
select the same GeoParquet 1.1.0 writer. Select exactly one non-null
geographic or projected point column. It becomes the primary geometry,
with its original name, planar edges and little-endian WKB Point values
in x/y order. CRS84 uses the omitted-key default. EPSG:3857 uses the
same complete PROJJSON definition as the reader.

The writer preserves row order as returned, column order and nullability.
Scalar attributes may be Bool, Int64, Float64 or String. H3 cells become
UTF-8 hexadecimal strings, with the original logical type in the run
report. An H3 boundary, a measurement or another point in the same
result gives `GX-RUN-006`. The worker rejects nonfinite result numbers
before encoding, including Float64 attributes.

This profile writes one uncompressed row group with one
[PLAIN page](https://parquet.apache.org/docs/file-format/data-pages/encodings/)
per column, or zero groups for empty output. It accepts up to 4,096 fields,
1 MiB of combined field names and 1 MiB of geometry metadata. The parent
measures all pages, headers and the footer before allocating a fixed
buffer of at most 64 MiB. Encoding and size failures give `GX-RUN-006`
before staging. The same [fresh-file publication](run.md) and worker
sandbox apply as for JSON. The reported format is `geoparquet` and
the digest covers the binary file without a trailing newline.

## Verify

Build the matching CLI and worker as in the [README](../README.md).
With Python 3.10+ and PyArrow installed, run

```sh
python3 -B fixtures/spatial-alpha/vector.py target/debug/geox
```

The script creates temporary files with PyArrow and Python's binary struct
encoder. It checks axes, inverse transforms against labelled reference
coordinates, both WKB byte orders, hashes, output shape, metadata mismatch,
spoofed CRS definitions, late invalid records and failed publication.
PyArrow and the sandboxed DuckDB reader both read back exports containing
nulls, extreme numbers, Unicode and empty results.
