# Delegated-service provisional test at `0a028cf`

On 2027-01-02, the existing Ubuntu 24.04.5 Hyper-V guest received provisional
commit `0a028cf59a5db91a5017a9541129da4217eba5b2` through a verified Git
bundle. It was installed with GEOS using the guest's existing Rust toolchain
and DuckDB library. The earlier disposable 256 MiB ext4 image was remounted;
the previously authorized user-namespace setting and temporary non-piped
core-dump setting were used. These are not default-guest conditions.

The installed bounded entry successfully produced JSON and text previews,
published a 40-byte first-run result with mode `0600`, and refused to
overwrite it. It rejected a project outside the test volume with status 125.
When a run's stdout pipe was deliberately kept full, the entry returned 125
after approximately 5.36 seconds; the complete published output remained.

The candidate is **not accepted**. In five batches of four concurrent
previews, 15 succeeded and five returned 125 without a report. A separate
instrumented diagnostic attributed failures to a successful workload's
short-lived cgroup population during teardown. The diagnostic does not
replace a retest of corrected installed code. One earlier concurrent text
preview also returned 125; a standalone retry succeeded.

A separate synthetic delegated-service probe ran twice on the guest. Its
32 MiB workload group exhausted memory, both synthetic processes were killed,
the observer survived, and the `max`, `oom`, `oom_kill` and
`oom_group_kill` counters increased. The fresh service was removed. The
second raw result is retained on the guest at
`.geox-private/aggregate-probe-20270102a/results.jsonl` with SHA-256
`d584ec94954a15d278e0da365225ef351af2bfbafea6800c727ad163cca634bf`.
Its probe source SHA-256 was
`642632769cd3ca8765635cd5adfb71e70277b3f83fe979c5bf26941056c391ce`.
This is synthetic group-OOM evidence, not a real GeoX OOM verification.

The outer admission and report client remains outside the service's
512 MiB aggregate cap. The owner's whole-job requirement and final release
candidate remain open. Later code changes require fresh testing.
