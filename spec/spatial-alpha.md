# Spatial alpha contracts

GeoX supports forward and inverse projection of points in its square map
extent, 2D polygon interoperability and distinct area models. The
[conformance cases](../fixtures/spatial-alpha/README.md) distinguish CLI
checks from independent reference calculations.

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
checking with `GX-TYPE-001`. For a point read from a derived field, the IR
records `runtime_latitude_range` on the projection argument. Every row
reaching that operation must satisfy it. Invalid geographic coordinates
fail with `GX-DATA-001`. A valid geographic point outside the projection
domain fails with `GX-DATA-002`. Selecting away the projected field or
limiting preview output cannot suppress the failure. Publish no partial
result. A filter before projection can restrict its input.

## Inverse projection

`inverse_web_mercator(position)` transforms a non-null `Point<EPSG:3857>`
into `Point<OGC:CRS84>` with longitude first, in degrees. It is a numeric
transform, not a CRS assertion. The source must already satisfy the same
square map extent as the forward projection, including its inclusive metre
limits. For x and y in projected metres, the equations are:

```text
longitude = degrees(x / R)
latitude = degrees(2 × atan(exp(y / R)) − π / 2)
```

The exact projected map edges map to longitude −180° and +180°, respectively;
this prevents floating-point roundoff from taking a valid edge outside the
geographic point domain. Comparisons against independent reference results
allow an absolute error of 1e−10 degree per component.

At most four consecutive forward and inverse transforms can be nested in
one expression. Assign an intermediate point with `derive` before additional
transforms. This bounds generated SQL while retaining the same numeric steps.

## Source and transform requirements

The [vector reader](vector.md) supports a narrowly defined GeoParquet profile.
Additional geometry readers must retain the geometry kind, declared CRS,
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
  An unknown CRS must fail any operation needing a known CRS.
* [GeoJSON export](https://www.rfc-editor.org/rfc/rfc7946.html#section-3.1.1)
  in this profile uses geographic longitude then latitude. It rejects
  projected coordinates until explicitly transformed. Reject Z, M, epochs,
  spherical edges, polar geometry and antimeridian crossing geometries in
  this profile. Individual geographic points keep the domain defined above.
* Require distinct operations or explicit modes for planar and geodesic
  measurements. Document length and area units separately. Never interpret
  degrees as metres or projected map distances as ground distances.

## Planar point-in-polygon requirements

The [join contract](spatial-join.md) defines the supported bounded
inline and CSV zone relations.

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

File-backed joins authorize, pin, bound and fingerprint each input.
The [run report](run.md) records both snapshots and row expansion.
Compare any future index against the exhaustive join on the labelled cases.

## H3 hierarchy, boundary and area

Run this example against a copy of the [first-run project](../fixtures/first-run/README.md).

```geox
from pings
|> filter is_present(lon) and is_present(lat)
|> derive cell = h3(point(lon: lon, lat: lat), resolution: 2)
|> summarize events = count() by cell
|> derive parent = h3_parent(cell, resolution: 1)
|> derive ring = h3_boundary(cell)
|> derive area = h3_area(cell)
|> sort cell
```

The two events share cell `822d57fffffffff`. Its logical parent at level 1
is `812d7ffffffffff`. The ring starts and ends near
`[38.77754619105, 44.19857132248]`. The cell area is about
85,321,695,725.4 m². The count is still an event count. Computing a density
would require dividing it by the cell-specific area in the chosen units.

* `h3_parent` follows the H3 index hierarchy. At the same resolution it
  returns its argument. For a cell at resolution R, a target outside
  0 through R fails statically with `GX-TYPE-001`. Geometric containment
  does not follow from this relationship. At longitude 17°, latitude 45°,
  the parent of cell `821eaffffffffff` is `811ebffffffffff`, while indexing
  those coordinates directly at level 1 yields `811e3ffffffffff`.
* For `h3_area` and `h3_boundary` at resolutions 3 through 15, the H3
  **cell centre** must lie within ±85° latitude, inclusive. Closer to
  the poles, numerical errors in small cells can materially affect the
  result. Every row reaching either call is checked. An unsupported cell
  fails with `GX-DATA-003` even when a later stage drops the row or field.
  Levels 0 through 2 support the full globe. Indexing and logical parent
  lookup retain their full domains at all levels.
* `h3_boundary` preserves the native H3 vertex order and repeats the first
  pair at the end. Each pair is longitude then latitude in degrees.
  Pentagon cells and vertices introduced at icosahedron face crossings
  require variable ring lengths. Edges follow the H3 sphere. Polar and
  antimeridian-crossing cells retain that meaning, with longitudes in
  [−180°, 180°]. The ring is valid as typed JSON output only. GeoX does
  not treat these rings as planar polygons for joins or GeoJSON export.
* `h3_area` uses the pinned h3o implementation's spherical area of this
  individual cell, in square metres. It returns a positive finite number
  with type `Area<m²>`. It does not measure an ellipsoid or a projected
  polygon. Scalar arithmetic and implicit unit conversions are unsupported.

See the [independent H3 vectors](../fixtures/spatial-alpha/README.md#h3-reference-vectors)
for the tested tolerances. Child enumeration and polygon covers remain
outside this profile.

## Point distances

```geox
from pings
|> derive a = point(lon: 179, lat: 0)
|> derive b = point(lon: -179, lat: 0)
|> derive arc = great_circle_distance(a, b)
|> derive map = planar_distance(web_mercator(a), web_mercator(b))
|> select arc, map
```

Both results are nonnegative finite JSON numbers in metres. The type
records the measurement model. Comparison requires the same model.
Mixed CRSs, implicit unit conversions and scalar arithmetic on distances
fail during type checking. The checks on each point and projection
remain in force even if a later stage discards the result.

* `great_circle_distance` takes two geographic points and returns
  `SphericalDistance<m>`. The shorter arc crosses the antimeridian in
  this example, giving about 222,390.16 m. The sphere has a fixed radius
  of 6,371,008.8 m. This approximation omits WGS 84 ellipsoidal flattening.
  For unit position vectors u and v, the central angle in radians is
  `2 atan2(‖u − v‖, ‖u + v‖)`. This handles antipodes. Longitudes at the
  same pole and the two representations of the date line coincide.
* `planar_distance` takes two EPSG:3857 points and returns
  `ProjectedDistance<m>`. The Euclidean segment spans the map without
  wrapping, giving about 39,852,377.70 projected metres in the example.
  Web Mercator scale varies with latitude. The square map limits bound
  both axis differences and the length by the map diagonal.

Run `cargo test --locked --workspace -- distance` with worker dependencies.
The [distance tests](../worker/src/tests/distance.rs) allow a 1e−6 m
absolute difference from PROJ `geod -I -F %.12f +R=6371008.8` (input
latitude, longitude for each endpoint), or the Euclidean distance
between outputs of `cs2cs -f %.12f OGC:CRS84 EPSG:3857` (longitude,
latitude). The tolerance compares implementations of the same model.
It gives no bound on the difference from an ellipsoidal geodesic.

## Polygon area

Both operations take a non-null 2D Polygon or MultiPolygon from the
[vector profile](vector.md). Each polygon contributes the area of its first
ring minus those of all remaining rings. Winding direction has no effect.
Parts are summed. The reader validates topology with GEOS and rejects empty
or invalid inputs before filtering, including self-intersections, collapsed
rings, holes outside their shell and overlapping parts. There is no repair,
wrapping, snapping or implicit transformation.

* `planar_area(map_shape)` accepts EPSG:3857 and returns
  `ProjectedArea<m²>`. Integrate `y dx` around each ring in projected metres
  and take the absolute value. Map scale varies with latitude.
* `spherical_area(shape)` accepts OGC:CRS84 and returns
  `SphericalArea<m²>`. Use the same 6,371,008.8 m sphere as
  `great_circle_distance`. The geographic profile requires absolute
  latitude below 90° and total longitude span below 180° across all parts.
  The source's planar edges interpolate linearly in longitude and latitude.
  Integrate the spherical surface element `R² cos(φ) dλ dφ` over this
  region. Equivalently, take the absolute ring integral of
  `R² sin(φ) dλ`, with angles in radians. Each edge contributes
  `R² Δλ sin((φ₁ + φ₂)/2) sinc((φ₂ − φ₁)/2)`, where
  `sinc(x) = sin(x)/x` and `sinc(0) = 1`. This models neither ellipsoidal
  flattening nor great-circle edges.

JSON represents each area as a number. The two types and the H3 cell area
type cannot be compared to one another. Coordinates are interpreted as their
exact binary64 values. Projected area is accumulated exactly and rounded once
to binary64, nearest with ties to even. Spherical area uses the exact decimal
radius 31855044/5 metres and integer enclosures of π and the trigonometric
terms. A result is returned only when both enclosure endpoints round to the
same binary64 value, nearest with ties to even. See the
[numerical method](../docs/numerical-area.md) for the bounds and assumptions.

An exact total below the smallest positive normal binary64 value is rejected.
Spherical calculation also rejects when its bounded 1,280-bit retry cannot
certify one rounded result, including an exact halfway case. This is a
fail-closed resource/precision limit, not a claim that all valid polygons will
succeed. A failed check gives `GX-RUN-001` even if the result is discarded.
See the [area checks](../fixtures/spatial-alpha/check_area.py).
