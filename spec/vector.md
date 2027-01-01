# Vector interchange

The spatial alpha reads and writes a subset of [GeoParquet 1.1.0](https://geoparquet.org/releases/v1.1.0/)
and writes [RFC 7946 GeoJSON](https://www.rfc-editor.org/rfc/rfc7946.html)
Point, Polygon and MultiPolygon features. GeoJSON input, nullable geometries,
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
worker checks the sealed snapshot. Declaring any geometry requires exactly one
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
  required or optional. Every value must be non-null WKB of the declared kind (21 bytes for Point)
  in little or big endian order. The worker checks all rows even if a filter,
  projection, aggregation or preview would hide an invalid value.
* Column metadata requires `encoding` and `geometry_types` with a single exact geometry kind as above.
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

Schema and metadata mismatches, including null geometries, give `GX-SCHEMA-002`.
Malformed WKB and invalid coordinates give `GX-DATA-001`. For input point
errors, `expected` records the WKB byte length and each declared point
column's XY bounds and units. Errors in a separate `point()` call retain
the geographic longitude and latitude ranges. A failed run publishes nothing.

## Polygon and MultiPolygon columns

For example, declare `geom = "MultiPolygon<EPSG:3857>"` in a Parquet
schema and supply `"geometry_types":["MultiPolygon"]` with the full
EPSG:3857 definition. Both polygon kinds support both CRSs above.
The IR and run schemas describe each vector field with a `geometry`
object giving `kind`, `crs`, ordered `axes`, `unit`, `dimensions` (2) and
`edges` (planar). This metadata participates in the semantic hash.
Point transforms accept only Point. Geometry values cannot be sort or
group keys or operands of comparisons.

* The reader accepts exact 2D ISO WKB tags 3 and 6, with each embedded
  Polygon carrying its own byte order. Empty parts, trailing bytes,
  SRID flags and unsupported dimensions fail. Each value has at most
  4,096 XY pairs across all rings, counting closure. Rings must close
  exactly and have at least four pairs.
* CRS84 polygons must exclude both poles and span strictly less than
  180 degrees of longitude across all parts. There is no wrap or cut.
  EPSG:3857 uses the same square map extent as Point.
* The worker probes the [join runtime](spatial-join.md) before scanning
  polygon datasets, including empty datasets. GEOS checks the entire
  geometry for planar validity, including hole placement and interactions
  between parts. The worker reverses rings when needed to give a
  counterclockwise shell and clockwise holes. It performs no repair.
  Bad WKB, domain, budget or topology gives `GX-DATA-001`.
* JSON records and preview use an object with `type` and `coordinates`.
  A Polygon contains an array of rings, shell first. A MultiPolygon
  contains an array of Polygon coordinate arrays. A ring contains XY
  pairs. Read the field CRS from the schema. A projected geometry in
  ordinary JSON uses metres and cannot be exported to GeoJSON.

## Export GeoJSON

```sh
geox run main.geox --output out/observations.geojson --json
```

A `.geojson` extension (ASCII case insensitive) selects a FeatureCollection.
The result must have exactly one CRS84 geometry column.
For a projected point, explicitly derive `inverse_web_mercator(position)`
and select the geographic result without the projected column. Missing,
multiple, projected or boundary geometries give `GX-RUN-006` even when
there are no rows. No polygon, polar cap or antimeridian path is inferred
from individual points.

Every output row yields one Feature with positions in `[longitude, latitude]` order.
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
geographic or projected geometry column. It becomes the primary geometry,
with its original name, planar edges and little-endian WKB values
in x/y order. CRS84 uses the omitted-key default. EPSG:3857 uses the
same complete PROJJSON definition as the reader.

Both reference definitions contain data from the EPSG Geodetic Parameter
Dataset, owned by the International Association of Oil & Gas Producers
(IOGP). See the [EPSG Dataset Terms of Use](https://epsg.org/terms-of-use.html).
When sharing projected files, keep this acknowledgement and the terms
with the CRS metadata. GeoX does not add an attribution field to the file.
This credit concerns the reference system, separate from the provenance
of your geometries and attributes.

The writer preserves row order as returned, column order and nullability.
Scalar attributes may be Bool, Int64, Float64, String or `Timestamp<UTC,ms>`.
Timestamps use [canonical UTC text](rfc-utc-mobility.md) encoded as UTF-8. H3 cells become
UTF-8 hexadecimal strings, with the original logical type in the run
report. An H3 boundary, a measurement or another geometry in the same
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


With PyArrow and GDAL Python bindings (`osgeo`), also run
`python3 -B fixtures/spatial-alpha/check_polygons.py target/debug/geox`.
GDAL constructs independent WKB and reads both exported geometry formats.
The fixture checks symmetric difference, area, ring orientation, metadata,
late failures and publication.
