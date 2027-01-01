# USGS earthquakes: H3 cells and UTC days

This example counts real earthquake epicentres in resolution-2 H3 cells
and fixed UTC days. Each catalog record is one event, including separate
aftershocks. Counts describe this catalog snapshot; they are not an estimate
of earthquake hazard or a probability of future events.

![Bar chart of magnitude 5 or greater events by UTC day in January 2024; January 1 has 13 events and January 16 has none.](figure.png)

The bars show the saved GeoX daily results, including the day with zero
events. Source: U.S. Geological Survey, ANSS ComCat.

## Data and provenance

The [USGS Earthquake Catalog API](https://earthquake.usgs.gov/fdsnws/event/1/)
query selected the [USGS National Earthquake Information Center catalog](https://earthquake.usgs.gov/data/comcat/catalog/us/),
earthquakes with magnitude at least 5, and event times from 2024-01-01
through the start of 2024-02-01 UTC. The saved CSV contains no event at the
end boundary. [The exact query](https://earthquake.usgs.gov/fdsnws/event/1/query?format=csv&starttime=2024-01-01T00%3A00%3A00&endtime=2024-02-01T00%3A00%3A00&minmagnitude=5&eventtype=earthquake&catalog=us&orderby=time-asc)
was retrieved on 2027-01-01 at 08:59 UTC. USGS catalogs can be revised;
the included [snapshot](earthquakes.csv) makes this example reproducible.
It contains 133 events, each with `net`, `locationSource` and `magSource`
set to `us`. The file is 25,224 bytes and its SHA-256 is
`65fda7200835b3621b003a6c179d9c7367e28acf8aa44c9649d0785187f54e5d`.

Data courtesy of the U.S. Geological Survey, ANSS Comprehensive Earthquake Catalog,
USGS National Earthquake Information Center catalog. USGS identifies its
own data as U.S. public domain and asks for credit in its
[copyright and credits policy](https://www.usgs.gov/information-policies-and-instructions/copyrights-and-credits).
[ComCat event terms](https://earthquake.usgs.gov/data/comcat/data-eventterms.php/)
specify WGS84 latitude and longitude in decimal degrees. The pipelines use
longitude first for GeoX's CRS84 point. `time` is interpreted as UTC and the
24-hour windows start at midnight UTC. Only declared columns are used in the
calculations. GeoX reads the complete input file.

## Run

Build the matching CLI and worker using the [project instructions](../../README.md#run-the-example).
Run these commands from this directory with no existing `out` directory.

```sh
(
  set -e
  geox=../../target/debug/geox
  "$geox" check cells.geox --json
  "$geox" plan cells.geox --json
  "$geox" check daily.geox --json
  "$geox" plan daily.geox --json
  mkdir out
  "$geox" run cells.geox --output out/cells.json --json
  "$geox" run daily.geox --output out/daily.json --json
  python3 -B verify.py out
)
```

`mkdir` and GeoX's fresh-output requirement prevent overwriting an earlier
run. Both commands run offline. The verifier checks the snapshot digest,
query criteria, unique IDs, input reconciliation, recorded outputs and
daily counts against Python's UTC calendar. For an independent H3 check,
use an H3 C 4.1.0 shared library and add `--h3-lib /absolute/path/libh3.so`.
Without it the verifier explicitly reports that the H3 C check was skipped.

## Observed results

Both runs processed all 133 records, with zero filtered or invalid records.
The H3 result has 80 occupied cells. The daily result has 30 occupied days.
January 16 has no matching events and is absent from the grouped output.
The most populated cell was `822e77fffffffff` with 13 events, including
events near the Noto Peninsula, Japan. The busiest UTC day in this snapshot
was 2024-01-01, also with 13 events. The complete results are in
[expected-cells.json](expected-cells.json) and [expected-daily.json](expected-daily.json).

An independent H3 C 4.1.0 comparison matched all 80 cell counts, and
Python's UTC calendar matched every daily count. GeoX's three-row previews
were marked partial and the run reports recorded the snapshot digest.
