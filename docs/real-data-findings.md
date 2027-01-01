# Findings from the real-data examples

The [five examples](../README.md#real-data-examples) are reproducible tests,
not performance benchmarks. Their inputs are small, published snapshots.
They exercised CSV and GeoParquet input, UTC windows, H3 indexing, polygon
area, GeoJSON export, distance and projected spatial joins. The observations
below distinguish current documented limits from data-specific effects.

`python3 scripts/test-real-examples.py target/debug/geox` runs all eight
programs and verifies nine outputs, including input hashes, counts, plan
identity, preview results and the bundled references. Separate one-off
checks exercised one-row partial previews, existing-output preservation,
duplicate events, unmatched and multiply matched points, invalid coordinates,
truncated polygon WKB and timestamp precision. Those checks used modified
copies of the snapshots; they are not a general proof for arbitrary data.

## Useful improvements to consider

1. **Define finite floating-point comparison semantics.** The
   [weather example](../examples/weather-real/README.md#why-use-integer-tenths)
   found that a `Float64` filter can pass `check` yet fail with `GX-RUN-005`,
   even when its input values are finite. The plan correctly flags the
   documented `nan_comparison` unknown. An explicit finite-value contract
   and validation, or earlier diagnostics explaining the execution blocker,
   could make real measurements easier to use. The example instead converts
   exact decimal tenths to integers and rejects values requiring rounding.
2. **Make useful ordering easier to express.** The Glasgow distance and
   Natural Earth examples cannot use some desired sorts because String
   ordering is unspecified or the planner cannot rule out ties. Sorting the
   typed distance and area values triggers the tie limitation. Their
   verifiers compare results by keys instead. Consider explicit ordering
   semantics and a checked unique tie-breaker, with deterministic failure
   for duplicates.
3. **Reduce external vector preparation.** The
   [state-area](../examples/boundaries-real/README.md) and
   [spatial-join](../examples/join-real/README.md) examples use GDAL and
   PyArrow to prepare the supported formats and coordinates. A carefully
   specified GeoJSON or GeoPackage reader and explicit polygon transform
   could shorten that workflow. Such work would need axis, CRS, geometry,
   topology and publication tests before being advertised.
4. **Make data provenance and changes easier to inspect.** The examples pin
   source URLs, retrieval dates and SHA-256 digests because live catalogs
   and feeds can be revised. A source snapshot record and a comparison that
   explains added, changed and missing records would help users refresh data
   without confusing a changed source with a changed program.
5. **Support data-driven references where justified.** The
   [Glasgow example](../examples/transit-real/README.md) uses the origin
   coordinates from one NaPTAN row as explicit program literals. A bounded,
   typed way to select a single origin from a second dataset would avoid
   manually transferring coordinates, provided zero or multiple matches
   fail predictably.

The [Pacific Coast example](../examples/join-real/README.md) also has three
unmatched places because generalized map points and coastlines come from
different scales. This is a data interpretation issue, not by itself a
GeoX defect. Reporting unmatched counts helps prevent treating an inner
join as if every source feature had been assigned.
