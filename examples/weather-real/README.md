# How often did the temperature reach 30 °C near three Japanese cities?

During 1–7 July 2024 UTC, **171 of 504 hourly estimates** reached at least
30 °C. The Nagoya grid point had the highest single-day count, with 17 of 24
samples on 7 July.

| Query label | Returned grid center (lon, lat) | H3 cell at resolution 4 | Qualifying samples |
|---|---|---|---:|
| Nagoya | 137.00, 35.25 | `842e605ffffffff` | 66 |
| Osaka | 135.50, 34.75 | `842e611ffffffff` | 61 |
| Tokyo | 139.75, 35.75 | `842f5a3ffffffff` | 44 |

Counts derived from [weather data by Open-Meteo](https://open-meteo.com/),
licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
This example contains modified [Copernicus Climate Change Service](https://confluence.ecmwf.int/pages/viewpage.action?pageId=540567244)
information for 2024. Neither the European Commission nor ECMWF is responsible
for how the Copernicus information or data in this example are used.

![Heatmap of qualifying hourly temperature samples for Nagoya, Osaka and Tokyo from July 1 to July 7, 2024 UTC.](figure.png)

The heatmap shows the saved GeoX results. A zero is shown for a day with no
qualifying samples after verifying that all 24 hourly inputs were present.
Weather data by [Open-Meteo](https://open-meteo.com/); see the attribution above.

Each row represents a modeled air temperature at 2 m above ground at one
instant. The count measures sampling instants, without estimating how long
the heat lasted. H3 resolution 4 keeps these three grid centers distinct.
The values describe those points only. Each UTC day starts at 09:00 in Japan.
On 1 and 2 July no samples qualified, so those dates have no output rows.

## Run offline

[Build the CLI and worker together](../../README.md#run-the-example) and
start in `examples/weather-real` with no existing `out` directory.

```sh
(
  set -e
  geox=../../target/debug/geox
  "$geox" fmt --check main.geox --json
  "$geox" check main.geox --json
  "$geox" plan main.geox --json
  "$geox" preview main.geox --limit 3 --json
  mkdir out
  "$geox" run main.geox --output out/result.json --json
  python3 -c 'import json; assert json.load(open("out/result.json")) == json.load(open("expected.json"))'
)
```

The run reads 504 rows, filters 333, rejects 0 invalid rows and processes
171 rows into 15 groups. The preview shows the first three of those 15 rows.
The reference result was independently computed from the original Celsius
values using Python decimal comparisons and the H3 C library 4.1.0
(`latLngToCell`), then sorted by UTC day and cell.

## Source and preparation

The [Open-Meteo API](https://doi.org/10.5281/zenodo.7970649) provided
[ERA5 hourly data, Hersbach et al., ECMWF](https://doi.org/10.24381/cds.adbb2d47)
from the Copernicus Climate Change Service. The
[Historical Weather API](https://open-meteo.com/en/docs/historical-weather-api)
returns WGS84 grid centers and applies its default elevation adjustment.
The city labels identify the requested locations.

[Exact API query](https://archive-api.open-meteo.com/v1/archive?latitude=35.68,35.18,34.69&longitude=139.69,136.91,135.50&start_date=2024-07-01&end_date=2024-07-07&hourly=temperature_2m&models=era5&timezone=UTC)
retrieved on 2027-01-01 UTC. The saved response includes request timing
metadata that can vary between downloads. Open-Meteo's
[data licence](https://open-meteo.com/en/licence) permits reuse with attribution.
The [free API terms](https://open-meteo.com/en/terms) limit fresh requests to
non-commercial use.

| File | SHA-256 |
|---|---|
| `open-meteo.json` | `659a6357d68ec30ab8556aab82bb7b9ff556ba0b2f7b0bd11063695541c163c1` |
| `weather.csv` | `c969933f10f53a4c77deec1cbace9c4096cb641fdf36007d0bf7d3d8326e6d07` |

To reproduce the CSV with Python 3.10 or newer, run
`python3 prepare.py < open-meteo.json | cmp - weather.csv`. The script checks
each center, the zero UTC offset, units and all 168 hourly timestamps per
location. It adds city labels and UTC seconds, then flattens the arrays.
The converter reads JSON numbers as exact decimals. It accepts a temperature
only when its value in tenths of a degree Celsius fits a signed 64-bit
integer without rounding. Missing values, booleans and numeric strings fail
before the script writes any CSV. All 504 temperatures round-trip exactly,
including two at 30.0 °C. Run `python3 -B test_prepare.py` to check the
snapshot and exercise the conversion limits and timestamp checks.

## Why use integer tenths?

The example originally used integer tenths because Float64 comparisons were
unspecified in IR v4. GeoX now defines [non-null Float64 comparisons](../../spec/types.md#float64-comparisons),
so the existing latitude column can be compared directly:

```sh
(
  set -eu
  probe=$(mktemp --suffix=.geox)
  trap 'rm -f "$probe"' EXIT
  printf 'from weather\n|> filter latitude >= 35.0\n' > "$probe"
  ../../target/debug/geox check "$probe" --json
  ../../target/debug/geox plan "$probe" --json
  ../../target/debug/geox preview "$probe" --limit 1 --json
)
```

The preview validates the full input and reports 336 matching rows. The main
pipeline retains integer tenths to represent the source's decimal values
exactly; binary64 cannot exactly represent every decimal tenth. Nullable
comparisons, Float64 arithmetic, grouping and sorting have separate limits.
