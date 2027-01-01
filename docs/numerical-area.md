# Numerical method for polygon area

GeoX uses exact integer accumulation for projected area and bounded,
adaptive integer intervals for spherical area. These combine established
numerical techniques; this document does not claim an original mathematical
discovery. Adaptive exact arithmetic is a well-known approach to robust
geometry; see [Shewchuk's overview](https://www.cs.cmu.edu/~quake/robust.html).
The implementation uses no external multiprecision runtime: spherical
intervals use the pinned Rust `num-bigint` dependency.

## Inputs and geometric scope

Each coordinate is the exact value of the binary64 number read by GeoX.
Geometry must first pass the [vector profile](../spec/vector.md), including
the 4,096-pair limit, supported coordinate bounds and GEOS topology checks.
Planar area measures the EPSG:3857 map plane. Spherical area uses linearly
interpolated longitude/latitude edges on a sphere with the exact decimal
radius 31855044/5 m. It is not ellipsoidal or great-circle polygon area.

## Exact projected area

Every finite binary64 value is an integer multiple of 2⁻¹⁰⁷⁴. GeoX decodes
the sign, exponent and significand and accumulates the shoelace products
exactly in signed radix-2⁶⁴ bins. Including the factor 1/2, the common unit
is 2⁻²¹⁴⁹ m². The coordinate bounds and 4,096-pair cap limit the absolute
sum to fewer than 2²²¹¹ such units; 35 bins provide 2,240 bits. Each bin uses
`i128` with delayed carries and a bound on the number of chunks added.

The absolute ring sums are combined exactly as shell minus holes and then
across parts. A zero ring or nonpositive part fails. The final exact positive
total must be at least 2⁻¹⁰²² m²; otherwise GeoX rejects it. The total is
rounded once to nearest binary64, with ties to even. This makes a successful
result independent of winding, starting vertex, hole order and part order.

## Certified spherical area

For an edge with endpoints `(x,y)` and `(u,v)` in degrees, its signed
contribution before the common metre scale is

```text
(u − x) × sin((y + v)π/360) × sinc((v − y)π/360)
```

where `sinc(t) = sin(t)/t` and `sinc(0) = 1`. The common scale is
`R²π/180`. GeoX forms coordinate sums and differences as exact integers in
units of 2⁻¹⁰⁷⁴, including subnormal input values. At precision `p`, each
transcendental interval has integer endpoints in units of 2⁻ᵖ. The first
pass uses 160 bits; if it cannot certify a result, one retry uses 1,280 bits.

π is enclosed using Machin's identity `π = 16 atan(1/5) − 4 atan(1/239)`
and alternating series with outward integer rounding. Sine and sinc use their
alternating series on the supported angular range. Each nonnegative product
and division rounds the lower endpoint down and the upper endpoint up. The
first omitted alternating term encloses the remaining tail. Each series has
a fixed 128-term cap: reaching it widens the interval rather than asserting
an unproved result.

Edge intervals are added without further rounding. A ring interval becomes
its absolute-value hull, including zero when its sign is uncertain. Shells,
holes and parts are combined with directed interval subtraction and addition.
Each part must have a strictly positive lower bound. After applying the
positive metre-scale interval, both endpoints must be at least 2⁻¹⁰²² m²
and round to the same normal binary64 value, nearest with ties to even. Only
then is the value returned. This endpoint agreement, rather than a heuristic
based on cancellation, establishes the rounding result conditional on the
integer interval implementation and supported geometric model.

The finite precision cap can reject a mathematically valid result, including
an exact halfway value between two binary64 numbers. A tiny separate part may
force the wider pass and be slower. Failure is `GX-RUN-001` before publication,
including for a discarded value. Integer enclosures do not depend on host
`libm` trigonometric accuracy; they do not certify GEOS topology or an
ellipsoidal model. The worker deadline, memory cap and geometry budget remain
in force. The [area fixtures](../fixtures/spatial-alpha/check_area.py) and
module tests cover rounding boundaries, small inputs, holes, permutations,
near-pole cases and failure paths against independent references.
