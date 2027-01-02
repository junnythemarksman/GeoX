# Ubuntu 24.04 bounded-resource guest checks at `0031c65`

On 2027-01-02, the owner-provided Ubuntu 24.04.5 x86-64 Hyper-V guest ran
synthetic checks against commit `0031c65e10b0e78c3a92bfc9aaba528dd731e470`.
The CLI and worker were built together offline from that revision with Rust
1.95.0, incremental compilation and debug information disabled. Their
SHA-256 digests were respectively
`1dd337d350c6233ae086f0a64c17ad6d414e7f86f54aabcee8470056270e90a1` and
`2deb7f6d9d5462ba7ea1813f4f9d09a8f10e09107a1a91afa43f69242bddb9af`.
The guest used kernel `7.0.0-56-generic`, systemd 255, Bubblewrap 0.9.0,
Python 3.12.3 and the pinned DuckDB 2.0.1 library. The private build target
used 139 MiB. The guest's default AppArmor user-namespace restriction was
changed by the owner for testing; AppArmor itself remained enabled. Its
piped crash handler was temporarily replaced for the bounded-supervisor
checks. Results apply to that temporary configuration, not the stock guest.

A new, private 256 MiB ext4 image was mounted at the project root with
`nodev,nosuid,noexec`; the volume preflight reported a plausible dedicated
mount and 268,435,456 device bytes. This was a loop-backed test volume, not
an independently provisioned production filesystem. The experimental
[supervisor](../../scripts/geox_bounded.py) and its matching binaries ran
against synthetic fixtures only. Its user service read back 512 MiB memory,
zero swap, one-CPU bandwidth and 64 tasks.

- Preview and durable `run` succeeded. The 40-byte result matched the
  expected H3 record, had mode `0600`, and SHA-256
  `b14ff52697dda7d58fc41d7ce3c25d3cbcf433a8fe669b0ca9a14f3b65378204`.
  Retrying the same output returned `GX-RUN-006` without changing its bytes,
  inode or mode.
- A synthetic reserve consumed 215,760,896 bytes until the test filesystem
  reported zero available bytes. A new output returned `GX-RUN-006`, no new
  result appeared, and the prior result remained unchanged. The reserve was
  removed and its identity checked. This tested one full-volume case, not
  all possible filesystems or allocation failures.
- During a 500,000-row synthetic preview, the CLI and worker were observed
  in the same service cgroup with the expected memory, swap, CPU and task
  settings. Preview succeeded. A separate `SIGTERM` during an active worker
  returned the supervisor's incomplete status, published no output and left
  no observed service cgroup. This covers one pre-publication cancellation,
  not a stop immediately after publication.
- An undersized volume allowance and parent-directory traversal were rejected
  before publication. The existing result remained unchanged.
- A 32 MiB synthetic source stressed the CLI's pre-worker memory use. The
  supervisor returned its incomplete status, no output was created, the
  observed service disappeared, and a sampled `memory.peak` reached
  536,870,912 bytes. Local `max` events were observed, but the last sampled
  OOM counters were zero; this does **not** prove the exact cause of exit or
  establish a measured OOM kill. The synthetic source was removed afterward.

The standalone synthetic CPU throttling case passed. The existing group-OOM
probe failed twice with `ENODEV` while reading counters after its service
vanished; both services were subsequently confirmed absent. A separate
96 MiB service with `OOMPolicy=continue` kept its observer alive and recorded
local `max`, `oom` and `oom_kill` increments when its synthetic child was
killed. It does not verify group-OOM behavior in GeoX. The disposable GeoX
smoke harness passed preview, run and full-filesystem cases after the
namespace restriction was changed.

During teardown, the setup script restored the guest crash setting and
unmounted the test volume, but its loop-detach command used an unsupported
`--` argument and reported an error. The loop device's backing image and
unmounted state were checked before it was detached separately. The script
was corrected, and a later check confirmed that the image was not attached.
The 256 MiB test image and 139 MiB private build target were retained. The
owner-requested guest user-namespace restriction remained disabled; it was
not changed by the cleanup script.

These were exploratory checks; the ad hoc guest test drivers and full raw
reports were not retained as a complete replayable evidence bundle. The
M4 resource gate remains open: the supervisor is experimental and optional,
not the default execution path. A [targeted follow-up](m4-guest-bounded-followup-0031c65.md)
later exercised one memory termination, one join and one post-link
interruption. Broader reproducible failure and cleanup cases, production
storage and crash handling, and release-candidate review remain. The
[resource review](../m4-whole-job-resources.md) describes the limits.
