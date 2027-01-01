# Which Pacific Coast places fall inside their state outlines?

Natural Earth labels 82 places in California, Oregon and Washington.
[main.geox](main.geox) assigns them to states using only their coordinates
and the three state polygons. It finds **79 matches**.

| State | Source labels | Inside the outline | Unmatched |
| --- | ---: | ---: | --- |
| California | 48 | 46 | Mendocino, Monterey |
| Oregon | 18 | 17 | Astoria |
| Washington | 16 | 16 | None |

![Map showing 79 matched Natural Earth places and three unmatched coastal places in California, Oregon and Washington.](figure.png)

The map uses the saved join results and projected input outlines. Made with
Natural Earth.

All three unmatched points fall outside the generalized coastlines on this
map. The points and outlines come from maps at different scales. Natural
Earth selects places for display, so these counts describe the supplied
map features. Use a census for complete settlement counts and authoritative
local boundaries for jurisdiction decisions.

## Run offline

[Build the CLI and worker](../../README.md#run-the-example) together and
install the [required GEOS runtime](../../spec/spatial-join.md#runtime-and-verification).
From this directory, start with a fresh output directory.

```sh
(
  set -e
  geox=../../target/debug/geox
  for file in main.geox pairs.geox; do
    "$geox" fmt --check "$file"
    "$geox" check "$file"
    "$geox" plan "$file"
    "$geox" preview "$file" --limit 3 --json
  done
  mkdir out
  "$geox" run main.geox --output out/result.json --json
  "$geox" run pairs.geox --output out/pairs.json --json
)
```

Both runs should report 82 processed points, zero filtered or invalid rows
and three unmatched points under `counts.join`. Each of the 79 matched
points produces one pair. [pairs.geox](pairs.geox) shows them individually.
The summary returns three groups. The [inner join](../../spec/spatial-join.md)
uses `covers`, which includes boundaries. No point lands exactly on a
boundary, so `within(position, zones_3857(states))` gives the same pairs here.

Both programs use bytewise UTF-8 string ordering: the summary sorts by
state, and the pair output sorts by place and state. [verify.py](verify.py)
checks the bundled input hashes and compares the ordered results with the
independent reference. The place names are unique in this extract, so the
script can use them to identify the three unmatched points.

```sh
python3 verify.py
```

## Sources and optional rebuild

Made with Natural Earth. Both [public domain](https://www.naturalearthdata.com/about/terms-of-use/)
shapefiles were retrieved on 2027-01-01 UTC. They declare WGS 84 and store
longitude first, latitude second in degrees.

- [Populated Places, simple](https://www.naturalearthdata.com/downloads/10m-cultural-vectors/10m-populated-places/)
  version 5.1.2 at 1:10 million. [prepare.py](prepare.py) selects records
  with `adm0_a3` equal to `USA` and `adm1name` equal to one of the three
  state names. [places.csv](places.csv) keeps the name and point geometry
  in OGC:CRS84 order. GeoX projects these coordinates with `web_mercator`.
- [Admin 1 states and provinces](https://www.naturalearthdata.com/downloads/50m-cultural-vectors/50m-admin-1-states-provinces/)
  version 5.1.1 at 1:50 million. The script selects `iso_3166_2` codes
  `US-CA`, `US-OR` and `US-WA`, then projects the original vertices to
  EPSG:3857. [states.csv](states.csv) stores the names and Polygon or
  MultiPolygon coordinate arrays in easting, northing order in metres.

The script checks both archive SHA-256 hashes, the source CRS and axis
order, and the validity of the projected outlines. It projects the points
with GDAL and calculates the reference pairs using OGR intersection and
strict containment. This checks GeoX's projection and join independently
of its worker, though both paths use GEOS. Rebuilding requires Python 3
with GDAL 3 bindings. Tested with GDAL 3.8.4, PROJ 9.4.0 and GEOS 3.12.1.

```sh
work=$(mktemp -d)
base=https://naturalearth.s3.amazonaws.com
curl -fL "$base/5.1.2/10m_cultural/ne_10m_populated_places_simple.zip" -o "$work/places.zip"
curl -fL "$base/5.1.1/50m_cultural/ne_50m_admin_1_states_provinces.zip" -o "$work/states.zip"
python3 prepare.py "$work/places.zip" "$work/states.zip" "$work/rebuilt"
cmp places.csv "$work/rebuilt/places.csv" &&
  cmp states.csv "$work/rebuilt/states.csv" &&
  cmp expected.json "$work/rebuilt/expected.json" &&
  cmp expected-pairs.json "$work/rebuilt/expected-pairs.json"
```

Other projection library versions can change the last digits in `states.csv`.
Compare `run.join_inputs` with the bundled input hashes in `verify.py`.
