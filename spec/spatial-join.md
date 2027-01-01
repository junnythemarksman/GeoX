# Exact projected point-in-polygon joins

Use a small inline table of zones to assign events to one or more areas.
The following program expects non-null numeric longitude and latitude in
CRS84 degrees. Both squares include the common edge at x = 0.

```geox
from observations
|> derive p = web_mercator(point(lon: lon, lat: lat))
|> spatial_join zone = covers(zones_3857("west", "[[[-10,0],[0,0],[0,10],[-10,10],[-10,0]]]", "east", "[[[0,0],[10,0],[10,10],[0,10],[0,0]]]"), p)
|> summarize events = count() by zone
```

For projected GeoParquet points, use the existing point field directly.
To exclude the boundary, place the point first and use `within`.

```geox
from observations
|> spatial_join zone = within(p, zones_3857("east", "[[[0,0],[10,0],[10,10],[0,10],[0,0]]]"))
|> select name, zone
```

## File-backed zones

For a reusable right relation, declare a CSV dataset with exactly the two
non-null String fields `label` and `coordinates` in either order. Include
the CSV in the project's authorized read roots.

```toml
[datasets.districts]
path = "districts.csv"
format = "csv"

[datasets.districts.schema]
label = "String"
coordinates = "String"
```

```csv
label,coordinates
east,"[[[0,0],[10,0],[10,10],[0,10],[0,0]]]"
```

```geox
from observations
|> spatial_join zone = within(p, zones_3857(districts))
|> select name, zone
```

The single identifier in `zones_3857` names a declared dataset. Each CSV
row supplies one label and one coordinate array using the same projected
coordinate convention and bounds as an inline zone. The file is limited
to 1 MiB and 1–64 rows. Static checks require the declared schema. The zone
worker validates the file content, then the point worker verifies polygon
validity before scanning points. A null label, invalid coordinates or
invalid topology fails the job without publishing any result.

## Accepted inputs

* One `spatial_join` may appear before the first `summarize`. The assignment
  introduces a fresh non-null String field. `within(position, relation)` and
  `covers(relation, position)` are join conditions, available only in this
  stage. `position` must name a non-null `Point<EPSG:3857>` field.
* The inline form of `zones_3857` takes one to 64 alternating pairs of positional string
  literals. Each pair contains a label (1–128 UTF-8 bytes without controls)
  and a JSON array of Polygon or MultiPolygon coordinates. Each ring lists
  at least four XY pairs with the first repeated at the end. A Polygon lists
  its exterior ring first, then any hole rings. A MultiPolygon lists polygons.
  The whole table may use up to 4,096 pairs including closing vertices.
* The declaration asserts EPSG:3857, easting then northing in projected
  metres, with planar edges and no epoch. Coordinates are Float64 within
  the [square map extent](spatial-alpha.md). No implicit projection,
  antimeridian wrapping, polar geometry, Z or M ordinates are supported.
  Verify coordinate provenance before assigning this CRS.
* For literals, static checks reject unknown shapes, empty parts, unclosed rings,
  out-of-bounds coordinates, wrong types and unsupported forms with
  `GX-TYPE-003`. The worker checks the topology of every zone using GEOS
  validity before reading the dataset, including when no rows would join.
  Invalid zones such as self-intersections, holes outside the shell or
  overlapping parts fail with `GX-RUN-001`. GeoX never repairs or snaps them.

## Matches and accounting

The inner join tests every point and zone pair using GEOS planar predicates.
There is no approximate mode, grid prefilter or tolerance. Both predicates
match an interior point. Only `covers` includes exterior and hole boundaries,
including vertices. Neither matches inside a hole or between disjoint parts.
Each matching pair emits one row. Overlaps between different zone rows are
allowed. Duplicate labels, identical zones and repeated point rows preserve
multiplicity. Unmatched points emit no row. Later filters and aggregations
can reduce the output. See [row counts](run.md#row-counts).

Inline zones travel in the checked program and enter both source and
semantic hashes. For file-backed zones the CLI authorizes and pins both
inputs before either worker starts. Two sequential sandboxed workers each
inherit only their own file and an empty sealable snapshot. The first
returns bounded geometry and labels over its private reply pipe. The
second consumes them as typed data and binds labels as SQL parameters.
The CLI charges both snapshots against one input byte limit and both worker
exchanges against one deadline and reply budget. The workers must report
matching versions. They run sequentially within the same memory ceilings.
The copies are individually sealed at different times. Use stable datasets
for a consistent pair of snapshots. The existing output limits apply in
full, including to previews. A join can emit at most 64
pairs per left row and runs in time proportional to the number of candidate
pairs times the cost of the predicate.

## Runtime and verification

This Linux x86-64 worker requires trusted system GEOS 3.12.1 with C API
1.18.1 for joins and polygon input. Jobs using either capability add the individual files
`/lib/x86_64-linux-gnu/libgeos_c.so.1.18.1` and
`/lib/x86_64-linux-gnu/libgeos.so.3.12.1` to the sandbox read grant.
The worker loads the C API by absolute path and checks the version and
boundary behavior before scanning. Missing or incompatible GEOS fails with
`GX-RUN-002`. No installation or network access occurs.

From the repository root with PyArrow and a matching CLI and worker, run
`python3 fixtures/spatial-alpha/check_join.py target/debug/geox`. This checks
the [hand-labeled topology cases](../fixtures/spatial-alpha/topology.json)
against real GeoParquet points, including holes, overlaps and shared edges.
