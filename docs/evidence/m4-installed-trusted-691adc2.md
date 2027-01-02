# Installed trusted launcher at `691adc2`

On 2027-01-02, provisional commit
`691adc263f0c887648934feae88ab70cd49388ec` was transferred to the existing
Ubuntu 24.04.5 Hyper-V checkout and installed offline with GEOS. The guest
installation's `SHA256SUMS` and matching helper sources were checked. Tests
used a disposable 256 MiB ext4 image, the owner-authorized user-namespace
setting and a temporarily changed crash handler. These are not unchanged
stock-guest conditions.

The installed `bin/geox` returned the expected preview and published the
first-run result with mode `0600`. It returned the expected status 2 and
`GX-CLI-001` for a missing preview limit, refused an unverified project with
status 125, and refused to overwrite an existing output. Forty previews in
ten batches of four returned the expected row. A blocked report pipe returned
125 after approximately 5.4 seconds with the published file intact.

A private instrumented external-manager driver loaded the installed entry
through `runpy`; the service and its installed files were unmodified. It
used a 32 MiB deliberately invalid source to create pressure during GeoX
CLI source parsing. The driver pinned the CLI executable and pidfd, verified
workload membership, and recorded SIGKILL together with workload-local
`max`, `oom`, `oom_kill` and `oom_group_kill` increments. Parent-local OOM
counters remained zero. The manager returned 125 with no output or
publication and the service was removed. The source fixture was removed
after validation. This is not a worker or DuckDB OOM test. The private event
log SHA-256 is
`981f90880968d8ede50005376c03132e60b1a2c902eb490ca9aa30c07e422bba`;
the driver SHA-256 is
`a06d59a2015f2018cea279adfb56031067b1d6c81a8bddd160c02f7fa7b94430`.

Separate tests executed the installed command directly through its shebang.
Cancellation during an identified active worker returned 125 without
publication. Pausing the worker caused its 10-second policy timeout and
`GX-RUN-004`; no output was published. Both services disappeared and input
hashes remained unchanged. The private event log SHA-256 is
`c3357fba281f8e645e81f257aad9aa309f5c26d41f97b169d33e6676b07fa0b4`.

In a separate full-volume run, a verified temporary reserve reduced available
space to zero. The installed command returned `GX-RUN-006` and left all 14
prior outputs unchanged. Removing the identified reserve restored the
215,711,744 bytes available before the test. The private event log SHA-256 is
`22dc548d9eed8fc9ea2cfeb0b397dde1afeb04f31cfd3cf29aa248e6e4c24f9e`.

The guest test image was unmounted, its loop device detached and the
original piped crash handler restored. Empty build scratch was removed.
The owner-authorized user-namespace change remained in effect. The image,
installations and private evidence were retained.

The host Linux test and clean-install jobs passed at this commit, with five
optional evaluator tests skipped and no independent H3 C comparison supplied.
The clean-install job's positive conformance suites exercise the internal
engine; the guest cases above exercise the installed entry. The external
trusted manager, systemd infrastructure, report destination and backing-store
overhead remain outside the service limit. This record does not approve a
release or establish untested platforms and workload classes.
