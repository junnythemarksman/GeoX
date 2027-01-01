# Spatial alpha contracts

The first M3 operation is a forward projection of a geographic point. Only
[Forward projection](#forward-projection) describes current GeoX behavior.
The other sections specify acceptance criteria for future work. The
[conformance cases](../fixtures/spatial-alpha/README.md) distinguish CLI
checks from reference calculations. They do not establish the full M3 gate.

## Forward projection

```geox
from observations
|> derive geographic = point(lon: lon, lat: lat)
|> derive projected = web_mercator(geographic)
|> select geographic, projected
```

The example assumes non-null numeric fields. The constructor retains its
existing domain of finite longitudes in [−180, 180] and latitudes in [−90, 90].
The geographic axis order follows [OGC CRS84](https://docs.ogc.org/is/18-058r1/18-058r1.html).

| Value | Type | Coordinates in JSON | Units |
| --- | --- | --- | --- |
| Input | `Point<OGC:CRS84>` | `{"lon":40,"lat":45}` | degrees, longitude then latitude |
| Result | `Point<EPSG:3857>` | `{"x":4452779.631730943,"y":5621521.486192066}` | projected metres, easting then northing |

`web_mercator(position)` requires a non-null geographic point. It leaves the
original value unchanged. Passing a projected point to `h3` or projecting
it again fails with `GX-TYPE-003`. JSON object member order has no meaning.
Use the output schema to interpret each coordinate pair.

GeoX supports a **square tile map subset** of Web Mercator. Its inclusive
latitude bound is ±85.0511287798066° (approximately atan(sinh π) in degrees).
This bound defines the GeoX operation. It does not specify the EPSG area of
use. Both longitude endpoints are valid and map to opposite sides of the map.
Never wrap longitude, clamp latitude, transpose axes or choose a different
projection to accept an input.

For longitude λ and latitude φ converted to radians, use the
[Web Mercator equations](https://proj.org/en/stable/operations/projections/webmerc.html)
with R = 6,378,137 m.

```text
x = R × λ
y = R × asinh(tan(φ))
```

This projection is for map display. Its scale varies with latitude. Component
comparisons to the reference vectors allow absolute error ≤ 0.000001 m.
Input validity uses the exact inclusive bounds without this tolerance.

A direct nested constant such as `web_mercator(point(0, 86))` fails during
checking with `GX-TYPE-001`. For a point read from a derived field, IR v2
records `runtime_latitude_range` on the projection argument. Every row
reaching that operation must satisfy it. Invalid geographic coordinates
fail with `GX-DATA-001`. A valid geographic point outside the projection
domain fails with `GX-DATA-002`. Selecting away the projected field or
limiting preview output cannot suppress the failure. Publish no partial
result. A filter before projection can restrict its input.

## Future source and transform requirements

A future geometry reader must retain the geometry kind, declared CRS,
coordinate storage order, axis meanings, units, dimensions, edge model
and any epoch. Validate the declaration against the source encoding.
The initial reference cases admit only known two-dimensional CRS84 and
EPSG:3857, planar edges and no epoch. Reject ambiguous or unsupported
metadata before using a geometry.

* In [GeoParquet 1.1](https://geoparquet.org/releases/v1.1.0/) a missing
  `crs` key in a geometry column defaults to OGC:CRS84. Explicit `null`
  means unknown. Plain WKB has no such default. An explicit GeoParquet
  CRS is a PROJJSON object. Validate the definition before resolving an
  identifier. Missing `edges` means planar.
* GeoParquet WKB stores x then y even if the declared CRS uses another
  axis order. EPSG:4326 has latitude before longitude in its formal
  [axis definition](https://proj.org/en/stable/faq.html#why-is-the-axis-ordering-in-proj-not-consistent).
  Preserve that distinction. The initial profile rejects EPSG:4326 until
  explicit source normalization is defined. Never infer axes from ranges.
* A CRS assertion requires a trusted declaration and leaves numbers unchanged.
  A transform changes the numbers using a named operation between known CRSs.
  An unknown CRS must fail any operation needing a known CRS. Only the
  forward operation above exists. Inverse reference comparisons allow
  absolute error ≤ 1e−10 degree per component.
* Any future [GeoJSON export](https://www.rfc-editor.org/rfc/rfc7946.html#section-3.1.1)
  in this profile must use geographic longitude then latitude. Reject
  projected coordinates until explicitly transformed. Reject Z, M, epochs,
  spherical edges, polar geometry and antimeridian crossing geometries in
  this profile. Individual geographic points keep the domain defined above.
* Require distinct operations or explicit modes for planar and geodesic
  measurements. Document length and area units separately. Never interpret
  degrees as metres or projected map distances as ground distances.

## Future planar point-in-polygon requirements

The reference space is EPSG:3857 with east/north coordinates in metres.
Require equal known CRSs, axes, dimensions, units and planar edges.
Accept valid nonempty Polygon and MultiPolygon operands. Reject missing,
empty, invalid and mixed-space geometry. No silent repair, snapping or
implicit reprojection. Use [Simple Features](https://www.ogc.org/standards/sfa/)
geometry validity and compare to the [GEOS C API](https://libgeos.org/doxygen/geos__c_8h.html).

| Point location | [within(point, area)](https://postgis.net/docs/ST_Within.html) | [covers(area, point)](https://postgis.net/docs/ST_Covers.html) |
| --- | --- | --- |
| Interior of a part, outside all its holes | true | true |
| Exterior ring edge or vertex | false | true |
| Hole ring edge or vertex | false | true |
| Inside a hole, between parts or outside | false | false |

Emit each matching pair of source rows once. Different rows at identical
coordinates remain distinct. Overlapping zones and shared boundaries can
produce multiple matches. Keep separate counts of left rows, matched left
rows, unmatched left rows, left rows with multiple matches and emitted
pairs. An index must retain a superset of matching pairs and refine every
candidate with the exact predicate. A polygon fill based on cell centres
alone can miss matches.

Before enabling joins, authorize, pin, bound and fingerprint each input,
account for combined resource limits and update the plan and run schemas
to represent both sources and possible row expansion. Compare any indexed
implementation against an exhaustive join on the labelled cases. Geometry
I/O, joins, measurement, H3 extensions and time semantics remain separate
[M3 roadmap items](../GeoX_ROADMAP.md).
