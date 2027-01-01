# UTC spatial events

[main.geox](main.geox) groups all five synthetic events by a fixed UTC
hour and an H3 resolution 2 cell. The CRS84 position uses longitude
then latitude and maps to `822d57fffffffff`, independently checked in
the first-run fixture. [expected.json](expected.json) lists the three
groups in window/cell order. Repeated events count separately.
[The timestamp contract](../../spec/rfc-utc-mobility.md) specifies
the input syntax and half-open windows.

From the repository root with a matching CLI and worker built, run

```sh
python3 -B fixtures/mobility-utc/verify.py
python3 -B fixtures/mobility-utc/acceptance.py target/debug/geox
```

The first command checks the reference data with Python's UTC calendar.
The second requires PyArrow (tested with 23.0.0). It runs both CSV and
Parquet text inputs in temporary projects, checks schemas and counts,
compares seven-hour windows with Python, and exercises the largest
permitted duration. Each [invalid.csv](invalid.csv) row is an independent
negative case. Its reason is a test label. The runner checks late failures
under limited preview and run, including discarded columns, and verifies
the output directory stays empty.
