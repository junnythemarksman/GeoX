# Third-party notices for Locyx

Locyx (formerly GeoX) code is licensed under the [Apache License 2.0](LICENSE). Third-party
software and data retain their own terms. This index accompanies the source
and private Linux installations. Redistribution review is still open.

## Linux x86-64 installation

| Material | Notices and coverage |
| --- | --- |
| Rust packages | [Cargo license files](docs/evidence/LICENSES-cargo.md) and [declared terms](docs/evidence/cargo-inventory-linux-x86_64.json) cover the target-specific workspace graph, including build dependencies. |
| Rust H3, GeoParquet and math libraries | [Supplementary credits](docs/evidence/third-party-notice-draft.md) include H3, Apache Thrift, Apache Parquet Format, integer encoding, zmij and libm. |
| DuckDB 2.0.1 | The installer copies the shared library. [Native licenses](docs/evidence/LICENSES-native.md) cover the DuckDB source license and component notices. The Rust binding has a [separate MIT notice](docs/evidence/third-party-notice-draft.md#worker-database-binding-and-native-library). |
| GEOS 3.12.1 | GeoX can load GEOS for polygon and join operations. Ubuntu supplies the libraries separately. [Package notices and LGPL 2.1](docs/evidence/LICENSES-native.md) accompany this installation. |
| Rust standard library | The [offline runtime notices](docs/runtime-notices/README.md#rust-1950) include the Rust 1.95.0 copyright report and licenses for the five runtime packages identified in both executables. |
| DuckDB embedded data | [Unicode and time-zone credits](docs/runtime-notices/README.md#duckdb-201-embedded-data) cover CLDR 48, Unicode Character Database 17.0.0, ICU data and IANA 2026f. |

## Reference systems, samples and figures

The OGC:CRS84 and EPSG:3857 definitions use data from the EPSG Geodetic
Parameter Dataset, owned by the International Association of Oil & Gas
Producers (IOGP). See the [EPSG terms](https://epsg.org/terms-of-use.html).
Projected GeoParquet exports include EPSG:3857 metadata. Preserve this credit
and the terms with derived files. See the [vector contract](spec/vector.md#export-geoparquet).

The [source credits](docs/evidence/source-notice-draft.md) describe the
synthetic fixtures, H3 reference library, datasets, transformations and
figures. Keep those credits with any extracts or charts. The first-run
fixture ships in private installs. The larger examples and benchmarks
are available in the source tree.

- Weather data by [Open-Meteo](https://open-meteo.com/) under
  [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Includes modified
  Copernicus Climate Change Service information for 2024. Neither the European
  Commission nor ECMWF is responsible for how the information or data are used.
- UK Department for Transport NaPTAN data © Crown copyright. Contains public
  sector information licensed under the
  [Open Government Licence v3.0](https://www.nationalarchives.gov.uk/doc/open-government-licence/version/3/).
- Earthquake data courtesy of the [U.S. Geological Survey, ANSS ComCat](https://earthquake.usgs.gov/data/comcat/catalog/us/).
- State boundaries and populated places made with [Natural Earth](https://www.naturalearthdata.com/about/terms-of-use/).

The [release review](docs/m4-rights-review.md) in the source tree identifies
unresolved matters, including generated data, runtime dependencies and
attribution. These materials alone do not authorize redistribution of an
installation. Some source links in the appendices require the checkout.
