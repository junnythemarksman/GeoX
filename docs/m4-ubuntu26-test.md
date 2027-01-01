# Ubuntu 26.04 Hyper-V test results

This historical exploratory record is outside the active M4 installation
profile. It does not add a gate requirement or an advertised supported OS.

On 2027-01-01, tests ran on an Ubuntu 26.04.1 x86-64 Hyper-V guest with
kernel 7.0.0-56-generic. The tested source revision was
`2cffa4cedc8fe6c2cf2c99121f809c027c353152`. These results do not establish
the outcome of a fresh Ubuntu 24.04 guest test.

The guest used Rust 1.95.0, DuckDB 2.0.1, Python 3.14.4, PyArrow 23.0.0,
PROJ 9.7.1 and GDAL 3.12.2. The native Ubuntu GEOS package was 3.14.1.
The project owner confirmed on 2027-01-01 that the Hyper-V guest was newly
installed. Image provenance and host configuration were not independently
verified.
GeoX's required GEOS 3.12.1 libraries were extracted from signed Ubuntu
24.04 packages and copied to their required system paths alongside the native
libraries. Those two copied files are not managed by the package manager.
The Python 3.14 PyArrow wheel was installed without the repository's
Python 3.12-specific wheel hash.

`scripts/ci-linux.sh test` passed, including the Rust workspace tests,
first-run acceptance, real-data spatial and UTC cases, affected-case tests,
benchmarks and agent evaluation smoke test. The independent H3 C comparison
was skipped because its reference library was not supplied.

`scripts/ci-linux.sh install` built and verified the installation and passed
schema checks, then failed in the UTC reference checker. Python 3.14 accepts
`24:00:00Z` as the next midnight, while the fixture expects that input to be
rejected. The worker separately checks the hour range. This failure has not
been fixed in the checker.

The remaining installation checks were run separately. Parquet UTC, float and
ordering checks, spatial reference checks, projections, joins, polygon
interchange and area checks passed. Resource-limit checks passed outside the
command sandbox, which otherwise prevented setting process limits. The UTC
reference and CSV and Parquet acceptance checks passed with a separate Python
3.12.16 environment and the hash-pinned PyArrow wheel. The separately installed
GeoX preview passed checksum verification and first-run acceptance.

The complete test logs are retained on the guest and are not included here.
