# Source distribution notice draft

**Incomplete, for M4 review.** These credits describe tracked material at
`90bccf38fd4d2bcfeee0f009e8d0ff644f6ac8c6`. The [GeoX license](../../LICENSE)
covers the project under Apache-2.0. Keep the separate credits below with
the relevant extracts, results and figures. The [Linux installation draft](third-party-notice-draft.md)
covers a different distribution. The [rights review](../m4-rights-review.md)
tracks decisions still needed before publication.

The [notice index](../../THIRD_PARTY_NOTICES.md) also accompanies private
installations. The [source asset checksums](source-assets.sha256) in the
checkout cover 52 files across the example, fixture, benchmark, evaluation
and CRS directories. The [first-run benchmark](../../benchmarks/README.md)
times the synthetic CSV. The [agent evaluation guide](../../evals/agents/README.md)
describes the public prompt packet, scripted controls and pilot reports.
No private trial directory is an input to this manifest.

## Examples and figures

### Weather

Weather data by [Open-Meteo](https://open-meteo.com/) under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/).
The [Open-Meteo API](https://doi.org/10.5281/zenodo.7970649) supplied
[ERA5 hourly data, Hersbach et al., ECMWF](https://doi.org/10.24381/cds.adbb2d47).
Contains modified Copernicus Climate Change Service information for 2024.
Neither the European Commission nor ECMWF is responsible for how the
Copernicus information or data are used.

The [weather example](../../examples/weather-real/README.md#source-and-preparation)
includes the saved API response, CSV, expected counts and heatmap. It
flattens the hourly arrays for three grid centers, adds city labels and
UTC seconds, converts temperatures to integer tenths of a degree Celsius
and counts samples at or above 30 °C by UTC day and H3 cell.
The [scaling benchmark](../../benchmarks/weather.md),
[cache experiment](../../benchmarks/h3-cache.md) and
[runtime comparison](../../benchmarks/compare_geospatial.md) reuse
the data in repeated and shuffled workloads. These credits also accompany
their JSON reports and both comparison PNGs.

### Transit

UK Department for Transport, [National Public Transport Access Nodes
(NaPTAN)](https://www.data.gov.uk/dataset/ff93ffc1-6656-47d8-9155-85ea0b8f2251/naptan).
NaPTAN data © Crown copyright. Contains public sector information licensed
under the [Open Government Licence v3.0](https://www.nationalarchives.gov.uk/doc/open-government-licence/version/3/).

The [Glasgow extract](../../examples/transit-real/README.md#snapshot-and-attribution)
keeps five fields from 45 active area 940 records and sorts them by code.
The program uses the Buchanan Street coordinates. The results and chart
give spherical distances to the other station access areas.

### Earthquakes

Data courtesy of the U.S. Geological Survey, ANSS Comprehensive Earthquake
Catalog, [USGS National Earthquake Information Center catalog](https://earthquake.usgs.gov/data/comcat/catalog/us/).
See the [USGS credits policy](https://www.usgs.gov/information-policies-and-instructions/copyrights-and-credits).
The [January 2024 snapshot](../../examples/usgs-earthquakes/README.md#data-and-provenance)
contains 133 events of magnitude 5 or greater. The expected results group
events by H3 cell and by UTC day. The chart shows the daily counts.

### State outlines and populated places

Made with Natural Earth. See the [source terms](https://www.naturalearthdata.com/about/terms-of-use/).
Both examples use [Admin 1 states and provinces](https://www.naturalearthdata.com/downloads/50m-cultural-vectors/50m-admin-1-states-provinces/)
5.1.1 at 1:50 million.

- The [New England example](../../examples/boundaries-real/README.md#source-and-optional-rebuild)
  converts six outlines to GeoParquet MultiPolygons, preserving vertices.
  The results and chart give areas on a sphere.
- The [Pacific Coast example](../../examples/join-real/README.md#sources-and-optional-rebuild)
  projects three state outlines to EPSG:3857 and selects 82 names and
  points from [Populated Places, simple](https://www.naturalearthdata.com/downloads/10m-cultural-vectors/10m-populated-places/)
  5.1.2 at 1:10 million. The two CSVs supply the join, expected matches,
  counts and map. The [project README](../../README.md) reuses the map.

## Coordinate reference systems

The [OGC:CRS84](../../worker/src/input/crs/crs84.json) and
[EPSG:3857](../../worker/src/input/crs/epsg3857.json) PROJJSON definitions
contain data from the EPSG Geodetic Parameter Dataset, owned by the
International Association of Oil & Gas Producers (IOGP). See the
[EPSG Dataset Terms of Use](https://epsg.org/terms-of-use.html).
The [reference system review](../m4-rights-review.md#reference-systems-and-fixture-data)
records PROJ 9.4.0 and EPSG v11.004. The [GeoParquet writer](../../spec/vector.md#export-geoparquet)
embeds the projected definition in exported metadata. Keep the credit
and terms with projected files. Review OGC rights and recipient notices
before distributing definitions or standalone exports.

## Fixture references

The [first-run guide](../../fixtures/first-run/README.md#independent-reference)
credits the [H3 indexing example](https://h3geo.org/docs/api/indexing/#latlngtocell)
and records independent checks with h3-js 4.1.0. The
[UTC example](../../fixtures/mobility-utc/README.md) reuses the first
cell. The [spatial cases](../../fixtures/spatial-alpha/README.md#reading-the-cases)
include projection results from PROJ 9.4.0 and hand-labelled topology.

The [C generator](../../fixtures/spatial-alpha/h3-reference.c) uses H3 C
4.1.0 for [18 reference vectors](../../fixtures/spatial-alpha/h3-reference.json)
also used by the [evaluator](../../evals/agents/README.md#what-a-score-means).
The [DuckDB comparison lockfile](../../spikes/duckdb-rs/Cargo.lock) pins
`h3ron-h3-sys` 0.17.0. The Rust package declares MIT. Its archive also
contains the C library with the following `libh3/NOTICE`.
The accompanying `libh3/LICENSE` matches the root Apache-2.0 text apart
from the root file's initial blank line. This credit identifies the C
reference library. Attribution for the worker's Rust H3 crates remains open.

```text
Copyright 2017-2021 Uber Technologies, Inc.

Licensed under the Apache License, Version 2.0 (the "License");
you may not use this file except in compliance with the License.
You may obtain a copy of the License at

   http://www.apache.org/licenses/LICENSE-2.0

Unless required by applicable law or agreed to in writing, software
distributed under the License is distributed on an "AS IS" BASIS,
WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
See the License for the specific language governing permissions and
limitations under the License.
```

## Checks and gaps

On 2027-01-02 the seven example inputs matched their guides or
[join verifier](../../examples/join-real/verify.py). Offline preparation
reproduced the weather CSV and both PROJJSON files. Compiling the generator
with the checksum-matched archive's `libh3/src/h3lib/lib/*.c` sources,
headers and generated `h3api.h` for 4.1.0 reproduced the reference JSON
byte for byte (SHA-256 `ed52c11536fca61984cc417b66ecbe1cd80b970a11271b92406df3bd10779fae`).
The [fixture instructions](../../fixtures/spatial-alpha/README.md#h3-reference-vectors)
describe the independent run. These checks establish reproducibility only.
The data owner still needs to confirm the original inputs and permission
to share fixture rows, reference outputs, benchmark and evaluation material.
Review credits for detached figures and any third-party material in the
examples. Keep private trials and raw captures outside the distribution.

The [registry inventory](cargo-lock-licenses.csv) records the license field
of 148 distinct crate versions in the four tracked Cargo lockfiles, across
all targets and features present in those locks. The columns mark membership
with 1 or 0. The root has 59 registry entries, `spikes/duckdb-h3` has 5,
`spikes/duckdb-rs` has 130 and its `sys-only` project has 38. The
[Linux graph](cargo-inventory-linux-x86_64.json) separately includes the
workspace packages and filters by target. The registry inventory preserves
legacy syntax, alternatives and conjunctions as declared. It cannot establish
which source was copied, linked or redistributed. Review file-level terms,
native components, Python tools and any vendored material separately.

The spike's `h3o` 0.7.1 has the same LICENSE bytes as `h3o` 0.12.0 and
`h3o-bit` 0.1.2. All three omit the copyright line referenced in the
[BSD conditions](third-party-notice-draft.md#worker-h3-indexing).
Confirm the intended attribution before distributing those components.

### Recheck the registry inventory offline

From the repository root with Python 3.11+ and the cached locked archives,
run this check. It also compares the H3 C notice above with the archive.

```sh
python3 -B - <<'PY'
import csv, hashlib, io, os, tarfile, tomllib
from pathlib import Path

cache = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry/cache"
locks = ["Cargo.lock", "spikes/duckdb-h3/Cargo.lock", "spikes/duckdb-rs/Cargo.lock",
         "spikes/duckdb-rs/sys-only/Cargo.lock"]
entries = {}
for i, lock in enumerate(locks):
    for p in tomllib.loads(Path(lock).read_text())["package"]:
        if "source" not in p:
            continue
        if p["source"] != "registry+https://github.com/rust-lang/crates.io-index":
            raise SystemExit(f"Review new source in {lock}")
        key = p["name"], p["version"], p["checksum"]
        entries.setdefault(key, [0] * len(locks))[i] = 1

out = io.StringIO()
checked_notice = False
rows = csv.writer(out, lineterminator="\n")
rows.writerow(["name", "version", "archive_sha256", "license", "root", "duckdb-h3",
               "duckdb-rs", "sys-only"])
for (name, version, digest), flags in sorted(entries.items()):
    base = f"{name}-{version}"
    file = next((f for f in cache.glob(f"*/{base}.crate")
                 if hashlib.sha256(f.read_bytes()).hexdigest() == digest), None)
    if file is None:
        raise SystemExit(f"Missing checksum-matched archive for {base}")
    with tarfile.open(file) as archive:
        def read(path):
            return archive.extractfile(f"{base}/{path}").read()
        pkg = tomllib.loads(read("Cargo.toml").decode())["package"]
        if (pkg["name"], pkg["version"]) != (name, version):
            raise SystemExit(f"Unexpected manifest in {base}")
        rows.writerow([name, version, digest, pkg["license"], *flags])
        if base == "h3ron-h3-sys-0.17.0":
            doc = Path("docs/evidence/source-notice-draft.md").read_bytes()
            notice = doc.split(b"```text\n", 1)[1].split(b"```", 1)[0]
            if read("libh3/NOTICE") != notice or read("libh3/VERSION") != b"4.1.0\n":
                raise SystemExit("Check the H3 reference version and notice")
            if read("libh3/LICENSE") != Path("LICENSE").read_bytes().removeprefix(b"\n"):
                raise SystemExit("Check the H3 license")
            checked_notice = True
if not checked_notice:
    raise SystemExit("Review the H3 reference source")
if out.getvalue().encode() != Path("docs/evidence/cargo-lock-licenses.csv").read_bytes():
    raise SystemExit("Review changed dependency declarations")
print(f"Verified {len(entries)} registry packages and the H3 reference notice")
PY
```
