# First GeoX compiler contract

The first compiler milestone takes the [fixture program](../fixtures/first-run/main.geox) and its project manifest through static checking, planning and local execution. This contract fixes the behavior needed to build that milestone. The broader language remains in the [roadmap](../GeoX_ROADMAP.md).

## Language and execution

1. Bind `from pings` to the manifest dataset. Resolve declared fields by exact name. For this fixture, both coordinates are nullable Float64 values. An empty CSV coordinate represents null. A duplicate header makes binding the input ambiguous.
2. `filter is_present(lon) and is_present(lat)` retains rows with both values present and refines both fields to non-null for subsequent stages. A present zero survives this check.
3. `point(lon: lon, lat: lat)` constructs a CRS84 point. For this slice, accept finite longitude in [−180, 180] and latitude in [−90, 90], in degrees. Reject a surviving invalid value before indexing. Pass latitude first when calling H3's latitude/longitude API.
4. `h3(position, resolution: 2)` returns a cell at a compile-time integer resolution from 0 through 15. Group by cell and count input rows, including repeated events.
5. `sort cell` orders the groups by ascending H3 index. Publish a JSON array of records containing a lowercase hexadecimal cell string and integer event count. Compare parsed JSON for correctness and require stable array order. For the canonical case, the run report includes `"counts": {"input":3,"filtered":1,"invalid":0,"processed":2,"groups":1,"output":1}`. All counts refer to rows at the named stage.
6. `check` and `plan` use the declared schema without scanning the input. The typed plan exposes scan, filter, point derivation, H3 derivation, aggregation and sort in that order. At run time, enforce policy, probe backend capabilities, validate data and stage the result before publication. A failed run preserves an existing output file.

The [run manifest](run.md) in a successful JSON report records the same counts, version information and digests. Its [schema](schemas/run-v4.json) describes the `run` field.

## First diagnostics

| Condition | Code | CLI exit | Test observation |
|---|---|---:|---|
| Malformed syntax | GX-PARSE-001 | 2 | Static diagnostic spans the token found where another was expected. |
| Unknown field | GX-BIND-001 | 2 | Static diagnostic spans the field token. |
| Resolution 16 | GX-TYPE-001 | 2 | Static diagnostic spans the integer literal. |
| Nullable coordinate passed to point | GX-TYPE-002 | 2 | Static diagnostic identifies the unrefined argument. |
| Failed [worker capability check](../worker/README.md#before-opening-the-dataset) | GX-RUN-002 | 3 | The worker stops before reading the dataset. An existing output remains unchanged. |
| Duplicate CSV header | GX-SCHEMA-001 | 5 | Input opening fails before processing records. |
| Null in a field declared non-nullable | GX-SCHEMA-002 | 5 | Preview and run reject the input even if a filter would discard the row. An existing output remains unchanged. |
| Coordinate outside its allowed range | GX-DATA-001 | 5 | No new output is published, even after earlier valid rows. |

## Implementation order

| Roadmap issues | First acceptance check |
|---|---|
| GX-003, GX-004, GX-005, GX-014 | Lock the working backend combination. Parse the canonical program and reject the malformed program with `GX-PARSE-001` and a half-open UTF-8 byte span. |
| GX-006 through GX-013 | Run static checks with the dataset file unavailable. Reject the binding and type errors above. Formatting preserves the typed plan. |
| GX-015 through GX-018 | Run the same pipeline on CSV, reordered CSV and Parquet. Compare against the checked-in expected records. Use the two-cell case for sorting and seeded output for failure tests. |
| GX-019, GX-020 | Repeat the fixture run offline from a clean setup with preinstalled dependencies and record versions and reconciled row counts. |

Once the CLI builds, run `python3 fixtures/first-run/acceptance.py /absolute/path/to/geox` from the repository root. The runner uses a temporary copy of the fixture project and checks CLI exits, diagnostics, results and preservation of prior output.
