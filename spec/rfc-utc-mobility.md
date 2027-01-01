# UTC timestamps and spatial event windows

The implemented profile counts events. It does not infer local times,
reconstruct trajectories, or identify people.

## Input and type

Declare `Timestamp<UTC,ms>` or `Timestamp<UTC,ms>?` in the manifest.
CSV fields and Parquet UTF-8 string columns use
`YYYY-MM-DDTHH:MM:SS[.fff]Z` with a mandatory uppercase T and Z and
zero-padded fields. An optional decimal fraction has one to three digits
and is padded on the right to milliseconds. The supported range runs
from 1970-01-01T00:00:00Z through 9999-12-31T23:59:59.999Z inclusive.
Dates follow the Gregorian calendar. Hours run from 00 to 23, minutes
and seconds from 00 to 59. Numeric offsets, whitespace, leap seconds,
invalid dates and excess precision fail. Native Parquet time types and
epoch integers are outside this text interchange profile.

An empty CSV field is null. In Parquet, only a physical null is null,
and an empty string is malformed. A non-null declaration rejects null.
As with other declared scalar fields the entire input is validated
before filtering. Any mismatch fails with `GX-SCHEMA-002` and exit 5.
For a nullable declaration, `filter is_present(timestamp)` narrows the
field for later stages. It cannot discard malformed input.

The worker uses signed 64-bit milliseconds since 1970-01-01T00:00:00Z,
independent of timezone, locale and clock. Source programs can compare
timestamps with timestamps, group by them and sort them under the usual
ordering rules. No implicit conversions or arithmetic are defined.
Output uses UTC text with exactly three fractional digits. GeoParquet
stores this as UTF-8. The typed plan and run schemas retain the declared
timestamp type.

## Fixed UTC windows

`utc_window(timestamp, hours: 1)` takes a non-null timestamp and a positive
compile-time integer count of whole hours. The usual argument and integer
constant rules apply. The maximum is 2,562,047,788,015 hours so the width
in milliseconds fits Int64. Out-of-range durations give `GX-TYPE-001`.
The result is a non-null `Timestamp<UTC,ms>`.

For instant t and width w in milliseconds the result is floor(t / w) × w,
computed with integer arithmetic. Since t is nonnegative the product
never exceeds t. Each window includes its start and excludes its end.
Windows do not restart at midnight, a year boundary or a clock change.

## Spatial event acceptance case

The [executable fixture](../fixtures/mobility-utc/README.md) counts every
event, including repeated timestamps and positions, grouped by UTC hour
and H3 cell at resolution 2. Ordering uses the complete group key.
Static checking does not read the dataset. Invalid timestamps or invalid
coordinates reaching point construction fail a run without publication,
including when a preview is limited or a later stage drops the result.
