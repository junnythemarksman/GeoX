# Opt-in trusted launcher at `36c2bea`

On 2027-01-02 the provisional commit
`36c2beaa5bcf8f4a1b53f16ebb0f815566c5e69f` was built with GEOS on the
owner's Ubuntu 24.04.5 Hyper-V guest. The checkout and installed checksums
were verified. The tests used the opt-in `scripts/geox_trusted.py` and a
dedicated 256 MiB loop-backed ext4 image. The guest's user-namespace
restriction was disabled by the owner and its piped crash handler was
temporarily replaced. This was not an unchanged default installation.

Both Linux CI jobs passed on the prepared WSL2 host at this commit. The
test job included the launcher regression suites and 16 affected-test
cases; five optional evaluator tests were skipped and the independent H3 C
comparison was not supplied. The install job's positive conformance checks
exercise the internal engine. The guest tests below exercise the opt-in
launcher with matching installed binaries, not the default installed entry.

The opt-in launcher passed JSON preview and first-run publication, preserving
owner-only output permissions. It refused an existing output without changing
it and refused the ordinary, unverified project directory. Forty previews in
ten batches of four returned the expected row. A deliberately blocked report
pipe returned status 125 after approximately 5.4 seconds while the already
published file remained complete.

A 32 MiB deliberately invalid source caused memory pressure during real
GeoX CLI source parsing. A private driver instrumented the external
manager's protocol hooks; the service, CLI and worker were unmodified. The
observer pinned the CLI's
executable and pidfd, verified its workload cgroup membership, and recorded
SIGKILL plus increases in the workload-local `max`, `oom`, `oom_kill` and
`oom_group_kill` counters. Parent hierarchical counters reflected the events
without parent-local OOM. The manager returned 125, emitted no report,
published no output and removed the service. This case does not establish a
worker or DuckDB OOM. The private event log SHA-256 is
`e105014ad1424be45b78f37ba05921cc34b5a16d816a99d8d66f0b5a3d8c9b54`;
the private driver SHA-256 is
`d0f7d67d0afb3a0ef9791beca14ee3426c98ee9b1ba99fbd3728159f8e0f2497`.

Cancellation during an identified active worker returned 125 with no
publication. A separately stopped worker reached the 10-second policy
deadline and returned `GX-RUN-004` with no publication. Both services
were removed. An initial observation attempt hit a transient `/proc`
descriptor race and was stopped before the planned signal; cleanup and
absence of output were verified before the fresh rerun. The successful
private event log SHA-256 is
`b8304ea276fae3d564e058e88267be486396dbd3cb9df10fa97f0a625eed8922`.

In a separate full-volume case, a uniquely created reserve consumed available
space on the verified disposable image. The job returned `GX-RUN-006`,
published nothing and preserved all 12 prior outputs. Removing the reserve
restored available space. The private event log SHA-256 is
`51f9590b12311dee8bdd01bd0225191e44bdb118d4618b8244d50e7994a1b82f`.

Afterward the volume was unmounted, its loop device detached and the original
piped crash setting restored. The owner's user-namespace restriction change
remained in effect. Empty build scratch was removed; the image and private
evidence were retained. The external trusted manager, systemd infrastructure,
report destination and backing-store overhead are outside the capped service.
This evidence does not approve a release or verify later code changes.
