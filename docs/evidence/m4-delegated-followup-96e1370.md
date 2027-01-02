# Delegated-service follow-up at `96e1370`

On 2027-01-02, provisional revision
`96e13703cbf3c6c561d8532051bbf6571b7a35c3` was installed from the existing
checkout on an Ubuntu 24.04.5 Hyper-V guest. The candidate was transferred in
a verified Git bundle and built offline with GEOS. The guest used the same
disposable ext4 image and modified user-namespace and crash-handler settings
described in the [previous test](m4-delegated-provisional-0a028cf.md).

The corrected installed entry passed 40 first-run previews in ten batches of
four concurrent processes; each returned the expected row. The previous
candidate had failed five out of 20 concurrent previews. A diagnostic run
observed successful workloads whose cgroup still reported populated briefly
after their pipes closed; the corrected supervisor gives successful teardown
a bounded grace period, while failures still trigger immediate cleanup.

A first-run job published the expected 40-byte result with mode `0600`, and
an attempt to reuse its name failed without changing its hash. A project
outside the test volume was refused with status 125. A deliberately full
stdout pipe caused status 125 after approximately 5.33 seconds; the already
published result remained complete. In separate runs, cancellation during an
active worker returned 125 without a report or output, and a stopped worker
reached its 10-second policy timeout, returned `GX-RUN-004` and left no output.
The test confirmed that the corresponding workers and service cgroups exited.
It did not exercise the 45-second service runtime limit.

The concurrent test's private result file has SHA-256
`3c56f3d2af6d9ee44cf61c7cb40bd40dae7349314455a799724a365b63144831`;
its driver has SHA-256
`6c61b2f2f1f72a28146c646eeff756cbc60a7f941614d296add392c4dff690f7`.
The cancellation and timeout report has SHA-256
`de432879fb8f9e5f5cea142c39a1a3e01d63b629828ce455b8bec6f4c7c674f4`.
Private copies are retained on both host and guest. These records do not
demonstrate an actual GeoX workload group OOM.

After testing, the volume was unmounted, its loop device detached, the
original piped crash handler restored, and no matching bounded service was
listed. Empty build scratch directories were removed. The owner-authorized
user-namespace restriction remained disabled. The test image and candidate
installations were retained.

The host's full Linux test and clean-install jobs passed from this revision.
Five optional evaluator tests were skipped, and the independent H3 C
comparison was not supplied. The install job's positive conformance suites
exercise the internal engine; the guest checks above exercise the installed
bounded entry. This is not a release sign-off: the admission and report client and
the systemd management processes remain outside the 512 MiB service cap,
and no actual GeoX group-OOM counter record has been established for this
revision. The owner's whole-job requirement and final release candidate
remain open.
