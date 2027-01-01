# Measure New England’s six state outlines

How much area do the state boundaries on a small-scale map enclose?
[main.geox](main.geox) reads one GeoParquet MultiPolygon per state and
returns the [spherical area](../../spec/spatial-alpha.md#polygon-area) in
square metres. Maine has the largest outline (about 83,241 km²), followed by
Vermont (24,532 km²) and New Hampshire (24,152 km²). Rhode Island has the
smallest (2,602 km²).

These figures describe the generalized polygons at 1:50 million scale.
Coastal detail and small islands can be missing. GeoX follows straight lines
in longitude and latitude on a sphere of radius 6,371,008.8 m. Use official
survey data for legal boundaries or precise land and water statistics.

![Bar chart comparing spherical areas enclosed by six generalized New England state outlines, with Maine the largest.](figure.png)

The chart sorts the saved results for display. Made with Natural Earth.

## Run offline

Build the [CLI and worker](../../README.md#run-the-example) together and
install the [required GEOS runtime](../../spec/spatial-join.md). Start in
this directory with a fresh `out` directory name. The snapshot is included.

```sh
(
  set -e
  geox=../../target/debug/geox
  "$geox" fmt --check main.geox
  "$geox" check main.geox
  "$geox" plan main.geox
  "$geox" preview main.geox --limit 6 --json
  mkdir out
  "$geox" run main.geox --output out/result.json --json
  "$geox" run map.geox --output out/states.geojson --json
)
```

Both runs should read and return six records with zero filtered or invalid
rows. [map.geox](map.geox) keeps the geometry so you can open
`out/states.geojson` in a GIS and shade each state by `area_m2`.
Row order is unspecified. Compare both outputs with the independent
[reference](expected.json) using Python 3. The coordinate digest checks
every longitude and latitude, including all three parts each for Maine,
Massachusetts and Rhode Island. The other states have one part each.

```sh
python3 - <<'PY'
import hashlib
import json
from pathlib import Path

def by_state(rows):
    return sorted(rows, key=lambda row: row["state"])

expected = by_state(json.loads(Path("expected.json").read_text()))
assert by_state(json.loads(Path("out/result.json").read_text())) == expected
collection = json.loads(Path("out/states.geojson").read_text())
assert collection["type"] == "FeatureCollection"
features = collection["features"]
assert by_state(f["properties"] for f in features) == expected
assert all(f["type"] == "Feature" and f["geometry"]["type"] == "MultiPolygon" for f in features)
coords = {f["properties"]["state"]: f["geometry"]["coordinates"] for f in features}
digest = hashlib.sha256(json.dumps(coords, sort_keys=True).encode()).hexdigest()
assert digest == "2557ec62014a394349f588b8bd5d5c2a4677b9c78fddf76432c5617a57881819"
print("All six states match.")
PY
```

## Source and optional rebuild

Made with Natural Earth. The [Admin 1 states and provinces layer](https://www.naturalearthdata.com/downloads/50m-cultural-vectors/50m-admin-1-states-provinces/)
version 5.1.1 is [public domain](https://www.naturalearthdata.com/about/terms-of-use/).
[prepare.py](prepare.py) verifies the archive SHA-256, selects `US-CT`,
`US-MA`, `US-ME`, `US-NH`, `US-RI` and `US-VT` by `iso_3166_2`, and
keeps only the state name and geometry. It wraps each single polygon in a
one-part MultiPolygon. It preserves the source vertices without reprojection,
simplification or repair.

The shapefile declares WGS 84 in degrees. GDAL reports data axes 2,1
relative to EPSG:4326, meaning longitude first and latitude second.
Swapping these axes still gives in-range numbers for New England.
GeoX trusts the declared axes, so the rebuild checks the source mapping
and the offline comparison checks the coordinates.
The [GeoParquet 1.1 snapshot](../../spec/vector.md) stores this order in
2D WKB with the default OGC:CRS84. The script also computes the reference
directly from the source rings using 60-digit arithmetic and rounds each
state total to binary64. For the GeoJSON digest it reverses the twelve
clockwise source rings to counterclockwise and sorts the keys by state.
This snapshot contains no holes.

Rebuilding requires network access for the download and Python 3 with
GDAL bindings, PyArrow and mpmath. The tested versions were 3.8.4, 23.0.0
and 1.2.1 respectively. Use a new destination directory.

```sh
work=$(mktemp -d)
curl -fL https://naturalearth.s3.amazonaws.com/5.1.1/50m_cultural/ne_50m_admin_1_states_provinces.zip -o "$work/states.zip"
python3 prepare.py "$work/states.zip" "$work/rebuilt"
cmp expected.json "$work/rebuilt/expected.json"
cmp states.parquet "$work/rebuilt/states.parquet"
```

The bundled `states.parquet` has SHA-256
`6734b082c8a78501f87ecd117948fcc29702f2bd2160c99d1f1c0e515ed28d9c`.
Parquet bytes can differ with other writer versions.
