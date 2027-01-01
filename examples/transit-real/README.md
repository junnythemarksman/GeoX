# How far is each Glasgow Subway station from Buchanan Street?

[The pipeline](main.geox) measures the great-circle distance in metres from
Buchanan Street to each of the other 14 station access areas. St Enoch is
closest at **589 m**, followed by Cowcaddens at **745 m**. These are distances
on a [sphere](../../spec/spatial-alpha.md#point-distances) of radius 6,371,008.8 m.
Rail routes and walking paths can be longer.

![Bar chart showing spherical distances from Buchanan Street to 14 Glasgow Subway access areas, with St Enoch the closest.](figure.png)

The chart sorts the saved results for display; GeoX's output order is
unspecified for this pipeline. NaPTAN data © Crown copyright, OGL v3.0.

## Run offline

[Build the CLI and worker](../../README.md#run-the-example) together. From
the repository root, use a fresh output directory.

```sh
(
  set -e
  cd examples/transit-real
  geox=../../target/debug/geox
  "$geox" fmt --check main.geox
  "$geox" check main.geox
  "$geox" plan main.geox
  "$geox" preview main.geox --limit 3 --json
  mkdir out
  "$geox" run main.geox --output out/result.json --json
  "$geox" run main.geox --output out/stations.geojson --json
)
```

Of the 45 input rows, the filter removes 30 platforms (`PLT`) and the origin
(`9400ZZGLBUC`). Its coordinates in the program come from that same record.
The remaining 14 access areas (`MET`) each produce one point with a distance.
Open `out/stations.geojson` in a map viewer to inspect them.

The preview shows three rows in unspecified order. To find the nearest
station and check both outputs, run the [verifier](verify.py) from the
repository root with Python 3.

```sh
python3 -B examples/transit-real/verify.py
```

The verifier checks the CSV hash and matches stations by unique `ATCOCode`.
It checks both outputs and [expected.json](expected.json) against the
snapshot, including longitude-first GeoJSON coordinates. It recomputes
distances with the haversine formula and allows a rounding difference of
`1e-6` m. The tolerance only measures numerical agreement.

## Snapshot and attribution

The UK Department for Transport publishes [National Public Transport Access
Nodes (NaPTAN)](https://www.data.gov.uk/dataset/ff93ffc1-6656-47d8-9155-85ea0b8f2251/naptan).
NaPTAN data © Crown copyright. Contains public sector information licensed under the
[Open Government Licence v3.0](https://www.nationalarchives.gov.uk/doc/open-government-licence/version/3/).

The [area 940 CSV](https://naptan.api.dft.gov.uk/v1/access-nodes?dataFormat=csv&atcoAreaCodes=940)
was retrieved on 2027-01-01 UTC. The live feed changes. Use the bundled
[glasgow.csv](glasgow.csv) to reproduce the results.

To recreate the extract, keep rows with `Status` equal to `active` and
`ATCOCode` starting with `9400ZZGL`. Sort by `ATCOCode` and save the five
columns `ATCOCode,CommonName,StopType,Longitude,Latitude` in that order with
the header, original values, UTF-8 and LF line endings. The
[NaPTAN schema guide, §8.2](https://naptan.dft.gov.uk/naptan/schema/2.5/doc/NaPTANSchemaGuide-2.5-v0.67.pdf)
specifies WGS 84 for longitude and latitude. GeoX uses those degrees in
longitude-first order (OGC:CRS84). The extract omits the separate grid coordinates.

| File | SHA-256 |
| --- | --- |
| Source `940Stops.csv` | `9d0c5e5e6a7bc088e7e194a3f71cc20396f39a734aabf34dce96d9badc94b4ca` |
| Bundled `glasgow.csv` | `56648087f51003f0ca127c437c5458ba900d22da2c3ee1f5273993c0e772f703` |
