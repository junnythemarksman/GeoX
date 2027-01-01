# Names, types and nulls

`geox check <file>` checks a program against the `geox.toml` in the current directory. It follows the rules on this page and never opens the data. The [grammar](grammar.ebnf) defines the syntax, and the table of builtin functions in [`src/registry.rs`](../src/registry.rs) defines the signatures.

A program with a syntax error is not checked any further. The same holds when the manifest has an error.

## Types

| Type | Values |
|---|---|
| `Bool`, `Int64`, `Float64`, `String` | the scalar types that a manifest can declare |
| `Timestamp<UTC,ms>` | a UTC instant at millisecond precision, using the [UTC text profile](rfc-utc-mobility.md) |
| `Point<OGC:CRS84>` | a point with longitude and latitude in degrees |
| `Point<EPSG:3857>` | a Web Mercator point with easting and northing in projected metres |
| `Polygon<OGC:CRS84>`, `MultiPolygon<OGC:CRS84>` | [2D rings](vector.md) in longitude and latitude degrees |
| `Polygon<EPSG:3857>`, `MultiPolygon<EPSG:3857>` | [2D rings](vector.md) in projected metres |
| `H3Cell<R>` | an H3 cell at the resolution `R` from 0 to 15 |
| `H3Boundary<OGC:CRS84>` | a closed H3 ring of longitude, latitude pairs in degrees with spherical edges |
| `Area<m²>` | an area in square metres |
| `ProjectedArea<m²>` | area in Web Mercator square metres |
| `SphericalArea<m²>` | surface area on the GeoX sphere in square metres |
| `ProjectedDistance<m>` | a Euclidean length in Web Mercator metres |
| `SphericalDistance<m>` | a great-circle arc length in metres |

A `?` after a type means that the value can be null. Cells of different resolutions have different types. The two point types are distinct. Neither supports comparison, grouping or sorting.

GeoX converts a value only when no information can be lost. An integer constant next to a Float64 becomes the Float64 with the same value, and it is an error when none exists. No other operand is converted, so an Int64 field cannot be combined with a Float64.

An integer constant consists of integer literals, `+`, `-`, `*` and parentheses. A field is never a constant, even when it was derived from one. A constant must fit Int64 at every step.

## Fields

A name refers to a field of the current stage. Names match exactly.

| Stage | Fields after it |
|---|---|
| `from` | the declared fields in the order of the manifest |
| `filter` | the same fields, where some may have become non-null |
| `derive` | the same fields and then the new one |
| [`spatial_join`](spatial-join.md) | the same fields and a non-null String label for each matching projected zone |
| `select` | the listed fields in the listed order |
| `summarize` | the `by` fields in the listed order and then the aggregates in the listed order |
| `sort` | the same fields |

`derive` cannot replace a field. The names after a `summarize` must all differ, and `select`, `by` and `sort` cannot list a field twice. An aggregate may take the name of a field that is not listed after `by`. Fields, functions, arguments and datasets have separate names, so `count = count()` is allowed.

## Expressions

| Expression | Operands | Result |
|---|---|---|
| `and`, `or`, `not` | Bool | Bool |
| `==`, `!=`, `<`, `<=`, `>`, `>=` | two values of one type other than Point, Polygon, MultiPolygon or H3Boundary | Bool |
| `+`, `-`, `*` | two Int64 or two Float64 values | the type of the operands |
| `/` | two Float64 values | Float64 |
| unary `-` | Int64 or Float64 | the type of the operand |

The result can be null when any operand can be null. A `filter` takes a Bool that may be null and keeps only the rows where it is true. Fields after `by` and `sort` can have any type except Point, Polygon, MultiPolygon or H3Boundary.

### Float64 comparisons

Two non-null Float64 values compare by their IEEE 754 binary64 values, with
no tolerance. Both signs of zero compare equal. Negative infinity precedes
every finite number and positive infinity follows every finite number.
Each infinity equals itself.

If either operand is NaN, only `!=` is true. The other five comparisons are
false, even for two NaNs. Consequently `x != x` detects NaN and
`not (x < y)` can differ from `x >= y`. These rules apply in both `derive`
and `filter`, including nested expressions.

NaN and infinities are present values. For a nullable field, use a separate
presence filter before comparing it, for example
`from readings |> filter is_present(x) |> filter x >= 30.0`. Otherwise
`null_operand` still blocks execution. Float64 arithmetic, grouping and
sorting retain their [existing limits](plan.md#unspecified-points).
Coordinates passed to `point` and numbers in JSON results must still be finite.

### String and Bool order

For non-null values, the six comparisons, grouping and sorting use the same
equality and order. Strings compare lexicographically as unsigned UTF-8 bytes.
The first different byte decides. A proper prefix sorts before its extension,
so the empty string comes first. Every byte counts, including an embedded
zero. Locale, case folding and Unicode normalization play no part.
For example, `"A"` precedes `"a"`, and `"é"` (U+0065 U+0301) differs from
`"é"` (U+00E9). For Bool, `false` precedes `true`.

### Deterministic sorting

`sort` compares keys from left to right. Each direction applies to one key
and defaults to ascending. Descending reverses that key's order. A sort
must pass one of two static checks.

- It includes all the `by` fields of the most recent executable
  `summarize`, identified by field ID. These fields distinguish the groups.
  For example, `summarize n = count() by state |> sort n desc, state`
  breaks equal counts by ascending state.
- It includes **every visible field** and all are non-null `Bool`, `Int64`,
  `String`, `Timestamp<UTC,ms>` or `H3Cell<R>`. For example,
  `select place, state |> sort state, place` can retain duplicate rows.
  Equal keys imply identical records, including at a preview cutoff.

GeoX keeps every occurrence of a duplicate. It assumes no source order or
uniqueness of input fields. An incomplete key can therefore give
`sort_ties` even on a file whose values happen to be unique. Nullable
and Float64 keys still prevent execution. A later sort replaces the
earlier order and a new `summarize` discards it. Each sort must pass
independently. A `filter`, `derive`, `select` or `spatial_join` immediately
after a sort still has [unspecified behavior](plan.md#unspecified-points).

## Functions

| Call | Arguments | Result |
|---|---|---|
| `is_present(value)` | any value | Bool |
| [`utc_window(timestamp, hours)`](rfc-utc-mobility.md#fixed-utc-windows) | a non-null UTC timestamp and positive constant whole hours | `Timestamp<UTC,ms>` |
| `point(lon, lat)` | non-null Int64 or Float64 values, with `lon` from -180 to 180 and `lat` from -90 to 90 | `Point<OGC:CRS84>` |
| `web_mercator(position)` | a non-null `Point<OGC:CRS84>` within the square map extent | `Point<EPSG:3857>` |
| `inverse_web_mercator(position)` | a non-null `Point<EPSG:3857>` within the square map extent | `Point<OGC:CRS84>` |
| `h3(position, resolution)` | a non-null `Point<OGC:CRS84>` and an integer constant from 0 to 15 | H3Cell of that resolution |
| `h3_parent(cell, resolution)` | a non-null `H3Cell<R>` and an integer constant from 0 to R | H3Cell of that resolution |
| `h3_boundary(cell)` | a non-null `H3Cell<R>` | `H3Boundary<OGC:CRS84>` |
| `h3_area(cell)` | a non-null `H3Cell<R>` | `Area<m²>` |
| [`planar_area(geometry)`](spatial-alpha.md#polygon-area) | non-null Polygon or MultiPolygon in EPSG:3857 | `ProjectedArea<m²>` |
| [`spherical_area(geometry)`](spatial-alpha.md#polygon-area) | non-null Polygon or MultiPolygon in OGC:CRS84 | `SphericalArea<m²>` |
| [`planar_distance(start, end)`](spatial-alpha.md#point-distances) | two non-null `Point<EPSG:3857>` values | `ProjectedDistance<m>` |
| [`great_circle_distance(start, end)`](spatial-alpha.md#point-distances) | two non-null `Point<OGC:CRS84>` values | `SphericalDistance<m>` |
| `count()` | none | Int64 |

Arguments can be given by position or by name. No function returns null.

The [H3 measurement domain](spatial-alpha.md#h3-hierarchy-boundary-and-area)
limits `h3_area` and `h3_boundary` to cells centred within ±85° latitude
at resolutions 3 through 15. Unsupported cells fail with `GX-DATA-003`.

`point` accepts Int64 because every whole number in the two ranges has an equal Float64. The range must be checked before the conversion. A literal coordinate outside its range is rejected by `check`, and every other coordinate has to be checked during the run.

`web_mercator` explicitly projects a geographic point for map display. It accepts the full longitude range of `point` and latitudes from −85.0511287798066 to 85.0511287798066 degrees inclusive. A directly nested `point` with a constant latitude outside this extent gives `GX-TYPE-001` at that latitude. Other latitudes are checked on the rows reaching the projection, even if a later stage discards the result. A valid geographic point outside the map extent gives `GX-DATA-002` at execution. There is no implicit transformation. See [spatial alpha](spatial-alpha.md) for axes and limits.

`count()` counts rows. It is allowed only as the whole value of a `summarize` field, and every such value must be an aggregate.

## Non-null fields

`filter is_present(x)` makes the field `x` non-null in all later stages. The call can also be one of several conditions joined by `and`, with or without parentheses. A call under `or`, `not` or a comparison changes nothing, and neither does a call on anything but a field. The filter does not change the type of `x` within its own condition.

A field derived from `x` before the filter keeps its own type.

## Errors

Every error exits with 2. One run reports all independent errors in the order of their position. An expression that contains an error has no type, so nothing that depends on it is reported.

| Code | Condition | Span |
|---|---|---|
| GX-BIND-001 | There is no such field at this stage. | the field |
| GX-BIND-002 | The manifest declares no such dataset. | the dataset |
| GX-BIND-003 | There is no such function. | the function name |
| GX-BIND-004 | A field name is repeated or already taken. | the later name, or the aggregate when it collides with a `by` field |
| GX-BIND-005 | The function has no argument of this name. | the argument name |
| GX-BIND-006 | Arguments are missing. This is not reported when the call also has GX-BIND-005. | the call |
| GX-BIND-007 | The call has too many arguments. | the first one too many |
| GX-BIND-008 | An argument is given both by position and by name. | the argument name |
| GX-TYPE-001 | A constant is outside the range of its argument. | the constant |
| GX-TYPE-002 | An argument can be null and must not be. | the value of the argument |
| GX-TYPE-003 | A value has the wrong type, or two operands have different types. | the value, or the operation up to the second operand |
| GX-TYPE-004 | A resolution is not an integer constant. | the value of the argument |
| GX-TYPE-005 | An aggregate is used outside `summarize` or inside a larger expression. | the call |
| GX-TYPE-006 | The value of a `summarize` field is not an aggregate. | the value |
| GX-TYPE-007 | An integer constant does not fit Int64. | the operation that overflows |

Spans leave out parentheses around a value.
