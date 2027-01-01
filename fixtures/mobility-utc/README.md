# Proposed UTC spatial-event fixture

These synthetic cases are acceptance data for the
[UTC time proposal](../../spec/rfc-utc-mobility.md). GeoX does not yet parse
timestamps or execute the proposed hourly grouping. They are not a passing
end-to-end test and contain no real location telemetry.

For each row in [events.csv](events.csv), construct a CRS84 point from
longitude then latitude, map it to H3 resolution 2, and group all events by
that cell and a fixed one-hour UTC window. The repeated coordinate maps to
`822d57fffffffff` in the existing independently checked first-run fixture.
Window ends are exclusive. [expected.json](expected.json) lists all groups
in window/cell order; all five input events are counted.

Each row in [invalid.csv](invalid.csv) is a separate negative case. A future
implementation must reject each timestamp without publishing a partial result.
The `reason` column is a test label, not a GeoX diagnostic code.

Run `python3 -B fixtures/mobility-utc/verify.py` to check the fixture using
Python's UTC calendar implementation. This is a reference check only.
