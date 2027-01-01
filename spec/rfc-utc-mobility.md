# Proposal: UTC time and a spatial event fixture

**Status: proposed, not implemented.** This document fixes a small acceptance
target before adding time types or mobility operators. It does not authorize
local-time inference, trajectory reconstruction, or identifying people.

## Input and type

Introduce a distinct non-null `Timestamp<UTC,ms>` type. Its interchange
syntax is a four-digit year, month, day, `T`, hour, minute and second,
an optional one-to-three-digit decimal fraction, and an uppercase `Z`.
Interpret the text as UTC, padding a fraction on the right to milliseconds.
Permit calendar years 1970 through 9999 and valid Gregorian dates. Reject
missing zones, numeric offsets, lowercase alternatives, whitespace, leap
seconds, more than three fraction digits, out-of-range fields and impossible
dates rather than guessing or rounding. A nullable declaration remains
explicitly nullable; null and empty values are not timestamps.

Represent an accepted instant internally as a signed 64-bit count of
milliseconds since 1970-01-01T00:00:00Z. Parsing is independent of host time
zone, locale and clock. Record the time type in typed IR and schemas, and
version the semantic plan and worker protocol when the type is implemented.
Do not treat a timestamp as an ordinary integer or String in source programs.

## Fixed UTC windows

The first proposed operation maps a timestamp to a fixed, positive whole-hour
window starting at the Unix epoch. Windows are half-open: an event at the
start is included, and an event at the end belongs to the next window. Use
integer arithmetic, checked overflow and a compile-time duration. No local
calendar days, daylight-saving transitions or time-zone database are involved.
The result retains the UTC millisecond type. Operator names and grammar remain
to be specified alongside implementation; no such operation exists today.

## Spatial event acceptance case

The [synthetic fixture](../fixtures/mobility-utc/README.md) combines UTC
window boundaries with the established CRS84/H3 first-run point. Each row is
an event, including repeated timestamps and positions. Count all rows; do not
deduplicate or infer visits, trajectories or individuals. Group by H3 level 2
and UTC one-hour window. Output ordering, if requested, is by window then cell.
The fixture specifies exact valid outputs and a separate rejection corpus.

Every invalid timestamp or coordinate that reaches its operation must fail the
whole run without publishing output, including when a preview is limited or a
later operation drops the result. A preceding explicit filter can narrow the
input only when the language has a documented validator for that predicate.
Static checking must not read dataset rows. The implementing change must add
parser, runtime, schema, counts, interoperability and independent UTC reference
tests, plus overflow, epoch, leap-day, month/year and half-open boundary cases.
