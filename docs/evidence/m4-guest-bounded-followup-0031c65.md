# Targeted bounded-resource follow-up on Ubuntu 24.04

On 2027-01-02, three targeted checks followed the [initial guest
investigation](m4-guest-bounded-0031c65.md). The guest used the same Ubuntu
24.04.5 x86-64 system, kernel `7.0.0-56-generic`, matching CLI and worker
built at `0031c65e10b0e78c3a92bfc9aaba528dd731e470`, and pinned DuckDB
library. The owner-authorized user-namespace restriction remained disabled.
A separate new 256 MiB loop-backed ext4 image was mounted as the test
project. The guest's piped crash handler was temporarily changed to `core`
for the test and restored afterward. These settings differ from the stock
Ubuntu configuration.

- **Memory limit:** An observer and the real GeoX CLI ran in a fresh user
  service with a 512 MiB memory limit and no swap. The CLI read a generated
  32 MiB source designed to exercise memory before worker startup. The CLI
  was killed with signal 9; the service's local `max`, `oom` and `oom_kill`
  counters increased by 46, 1 and 1, and `memory.peak` reached 536,870,912
  bytes. No output was published. The test used `OOMPolicy=continue`,
  `memory.oom.group=0` and an elevated child OOM score to keep the observer
  alive. It verifies this CLI/service configuration, **not** the
  experimental supervisor's group-OOM behavior.
- **Spatial join:** The experimental supervisor ran the bundled public
  Pacific Coast places/states join under its configured service limits. All
  79 ordered output records matched the saved reference, and the result had
  mode `0600`. Its SHA-256 was
  `e0fcb696737f381a22e39aabc97bd47b10c23c5d4f8359b5ce664e77dd1fafb3`.
  The original first-run manifest was restored after the test.
- **Interruption after publication:** For a first-run output, the observer
  filled the supervisor's stdout pipe, waited until the fresh output was
  visible, and then sent `SIGTERM` before draining that pipe. The supervisor
  exited 125. The complete 40-byte output remained with mode `0600` and
  SHA-256 `b14ff52697dda7d58fc41d7ce3c25d3cbcf433a8fe669b0ca9a14f3b65378204`.
  This demonstrates an uncertain-commit case: a non-successful supervisor
  result can coexist with a complete published file. It does not prove
  behavior for every timing or interruption mechanism.

The follow-up setup was then closed. A separate check confirmed that the test
volume was unmounted, its image had no loop attachment, the guest crash
pattern was restored to the original piped Apport handler, and no
`geox-bounded-*` services remained. The owner-requested user-namespace
restriction remained disabled. The separate test image and previously built
binaries were retained; temporary generated input files were removed.

These were focused, ad hoc experiments; a complete replayable bundle and
raw reports were not retained. They do not test an independently provisioned
production storage quota, cumulative CPU or I/O limits, crash durability,
all interruption timings, or the final release candidate. Normal `geox run`
and `geox preview` do not automatically use the experimental supervisor.
The M4 resource gate therefore remains open. See the
[whole-job review](../m4-whole-job-resources.md).
