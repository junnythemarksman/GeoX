# M4 whole-job resource review

This review covers the trusted-local Linux x86-64 profile. The individual
controls below are not a whole-job resource budget. On 2027-01-02 the owner
decided that verified whole-job memory, CPU and disk limits are required
before preview. Those limits are not yet implemented and verified; the
public preview gate remains open. This project does not claim protection
against hostile multi-user resource exhaustion.

## Control boundaries

| Resource | Current control | Whole-job limitation |
| --- | --- | --- |
| Worker memory | The worker has a 4 GiB virtual address-space ceiling; DuckDB receives a 1 GiB memory setting. | Neither is an aggregate RSS or cgroup memory limit for the parent, worker and kernel. The parent can buffer replies and encoded records. |
| Input and output | A run has a 256 MiB input-copy ceiling; a preview has a 64 MiB ceiling. Reply, preview and encoded-output limits are separate; the encoded run output is capped at 64 MiB. Manifests may impose tighter policy. | Input size does not bound decompression, cumulative I/O or total filesystem use. The parent reads the program source outside the worker sandbox. |
| Time and CPU | The parent enforces the worker-exchange deadline. Preview caps it at 30 seconds; policy can narrow it. DuckDB is configured for one thread. | The deadline is not a full command deadline: checking, publication and reporting also take time. There is no whole-job CPU-time or CPU-bandwidth quota. |
| Processes and descriptors | Worker seccomp denies process and thread creation; worker descriptor and file-size limits apply. The parent stops and waits for its direct child on exchange errors. | These restrictions are not a whole-job process, descriptor or cumulative disk quota. A hard kill after output linking can leave a complete file without a success report. |

Worker launch, sealed copies, cancellation and other security boundaries are
specified in [worker lockdown](worker-lockdown.md) and [run](../spec/run.md).
The worker reads cgroup metadata but GeoX does not create or configure a
whole-job cgroup. The host may impose its own limits; that does not make them
GeoX guarantees. Treat program sources, data, host and binaries as trusted,
and run only authorized work on stable inputs.

## Host evidence

On 2027-01-02, 14 compressed-Parquet and publication-boundary cases passed on
a prepared Linux `6.18.58.1-microsoft-standard-WSL2` x86-64 host using the
matching debug CLI and worker originally built at `46912aa`; their saved
binary checksums matched. Relevant source, worker, fixtures, Cargo inputs and
selector files were unchanged through `13acc01`. The run used Python 3.12,
PyArrow 23.0.0 and the verified DuckDB 2.0.1 library. It covered preview and
run, row and reply limits, late invalid input, inherited file-size limits,
and exactly 64 MiB and one byte above the encoded output limit. The 64 MiB
case produced the expected file; the over-limit case failed without a
publication. These are synthetic workloads, not resource-budget proofs.

The [runner](../scripts/test-resource-limits.py) records elapsed time,
`wait4` CPU and maximum RSS for a single process, and sampled sums of RSS
and PSS for the CLI and its direct worker. In that run the 64 MiB successful
publication recorded approximately 72,200 KiB maximum sampled RSS sum,
70,370 KiB maximum sampled PSS sum and 5.70 seconds user plus system CPU.
Observations are sequential, can miss short peaks, can include shared pages
in RSS and omit other kernel costs. Fixture generation is outside the
measurement. The harness's independent 30-second watchdog is a test limit,
not a GeoX guarantee.

Seven [synthetic sampler tests](../scripts/test_resource_sampling.py) passed,
including incomplete process observations, malformed IDs and independent RSS
and PSS peak lifetimes. They verify measurement bookkeeping, not enforcement.

The managed review sandbox exposed cgroup v2 mounted read-only, so no fresh
delegated cgroup could be created within that sandbox. Do not infer whole-job
limits or cleanup behavior from the worker's existing limits.

Outside that managed sandbox, the same host exposed a working user systemd
service. Short-lived synthetic services read back a 512 MiB memory maximum,
zero swap, one-CPU bandwidth and 64-task maximum. A separate 20% CPU service
recorded 15 throttled periods during a 1.5-second busy loop; a 96 MiB memory
service recorded an OOM kill of a synthetic allocation child. A first-run
GeoX preview also succeeded in a transient 512 MiB, zero-swap, one-CPU,
64-task service with a 45-second service runtime limit; the service reported
20,459,520 bytes in `memory.peak`. This was one compatibility smoke test,
not proof of GeoX-wide containment, child membership under all conditions,
timeout or cleanup behavior, disk quotas, or the release candidate.

Two further host experiments used temporary bubblewrap mount namespaces.
An 8 MiB tmpfs refused the second of two synthetic files once their combined
size exceeded its capacity. In a separate user service with the 512 MiB
memory, zero-swap, one-CPU and 64-task settings, a read-only root and a
private 128 MiB tmpfs, a copied first-run project completed both preview
and publication; the output matched its synthetic expected record. The tmpfs
and output disappeared with the namespace. These exploratory checks did not
exercise a GeoX job at the storage boundary, validate every write path,
inspect worker cgroup membership or prove cleanup after failure. They are not
an implemented or verified production supervisor.

The opt-in [cgroup enforcement probe](../scripts/check_whole_job_enforcement.py)
was independently rerun on the host outside the managed sandbox. It placed
two synthetic processes in each disposable service and verified control
readbacks. The CPU case observed 20 throttled periods; the memory case
observed increases in local limit, OOM and OOM-kill counters. Separate cases
exercised a service runtime timeout and an explicit stop. All four cgroups
were removed. This uses synthetic processes rather than GeoX and does not
establish quota-backed storage or production supervisor behavior. Its
[offline tests](../scripts/test_whole_job_enforcement.py) do not create
services or apply memory pressure.

An opt-in [synthetic smoke harness](../scripts/check_whole_job.py) now
repeats a bounded preview, run and full-filesystem failure in three fresh
user services. On this host it verified the configured cgroup readbacks,
the private 8 MiB tmpfs, fixture results and output permissions; an
independent rerun passed all three cases. It requires a matching trusted
CLI and worker, the verified DuckDB library at its build-time path, user
systemd and bubblewrap. From a prepared host, run:

```sh
python3 -I -B scripts/check_whole_job.py /absolute/path/to/geox /absolute/path/to/libduckdb.so
```

The harness is deliberately limited to synthetic data and disposable
outputs. It records counters while each unit exists and fails on missing
controls or unsupported setup. Its timeout and interruption handling has
mocked tests only; actual forced-stop cleanup, throttling, OOM and durable
output behavior are outside this harness. The independent
[unit tests](../scripts/test_whole_job.py) require neither systemd nor mounts.

## Remaining release work

Before claiming aggregate containment, independently test each job in a fresh,
delegated cgroup that includes the CLI and all descendants from launch.
Verify configured limits, failure and cleanup behavior, memory and process
events, and aggregate observations using a trusted external observer. A CPU
bandwidth limit is different from cumulative CPU time; an external whole-job
wall deadline is separately needed. Include timeout and cancellation, both
execution modes, joins, compressed inputs and publication interrupted at
relevant stages. Record platform and cgroup configuration and test the final
candidate. Do not create or alter host-wide cgroups merely to complete this
review.

A possible test setup is a delegated service or disposable writable cgroup
subtree with a separate supervisor. Before starting GeoX, the launcher must
enter the new job group and verify membership and limit readbacks; moving an
already running CLI can invalidate assumptions about its sandbox setup. The
supervisor should retain the group long enough to read `memory.peak`,
`memory.events`, `cpu.stat` and `pids.events`, then terminate remaining
members and verify that it is empty. Missing controls, counters or cleanup
are inconclusive. This is an untested proposal, not a supported deployment
recipe. A service wrapper's client process is not sufficient evidence that
its detached job was measured or terminated.

For the delegated-parent approach, the following command performs a
read-only eligibility check:

```sh
python3 scripts/cgroup_preflight.py /absolute/path/to/delegated-parent
```

Its successful result means only that the specified parent appears plausible;
it never verifies child creation, enforcement, cleanup or storage quotas.
It does not determine whether a service manager can create a separate
limited unit. Its [unit tests](../scripts/test_cgroup_preflight.py) use
synthetic files and do not alter cgroups.

The owner selected separately provisioned, quota-limited project storage.
An initial read-only [volume preflight](../scripts/volume_preflight.py)
checks a narrower option: a dedicated ext4 filesystem mounted at the project
root, with a bounded device and filesystem size and no nested or aliased
mounts. It rejects ordinary directories and cannot validate arbitrary
per-directory quotas. For example:

```sh
python3 scripts/volume_preflight.py /absolute/project/mountpoint --max-bytes 1073741824
```

The preflight is advisory and assumes trusted, stable provisioning with an
internal journal and no concurrent external writers or mount changes. It
does not provision storage or establish enforcement. Its
[unit tests](../scripts/test_volume_preflight.py) use synthetic observations;
no eligible dedicated volume was available for a positive WSL host test.

An [experimental bounded supervisor](../scripts/geox_bounded.py) combines
the volume check with a limited user service and mount namespace. It passes
GeoX's own output path to the CLI so normal fresh-name publication remains
in effect. The prototype requires a dedicated ext4 volume, matching trusted
binaries, a non-piped host core-dump configuration and stable trusted host
provisioning. It fails closed when these checks cannot be established.
Its [synthetic unit tests](../scripts/test_geox_bounded.py) passed. A later
[Ubuntu guest investigation](evidence/m4-guest-bounded-0031c65.md) exercised
preview, durable publication, no-overwrite, storage exhaustion and
cancellation on a disposable loop-backed volume under temporarily modified
guest settings. A [targeted follow-up](evidence/m4-guest-bounded-followup-0031c65.md)
covered one real CLI memory termination, one join and one interruption after
publication. The default private installation now routes `geox run` and
`geox preview` through this supervisor and refuses unavailable controls;
the Cargo-built developer CLI and explicitly unbounded developer install
do not. The installed entry point and its changes have not yet been verified
on a dedicated volume. Its service uses fixed memory, swap, CPU-bandwidth,
task and elapsed-time limits; the outer launcher, caller-side report
redirection, service manager and backing-store overhead are outside that
boundary. The limited guest checks do not establish production enforcement
or satisfy the M4 requirement.

The owner requires verified whole-job limits for preview. Cgroup controls do
not themselves supply a cumulative disk-space quota: the final design must
also bound all relevant writable storage using a verified quota-backed
filesystem or another mechanism that covers the job's actual write paths.
A capacity quota bounds space used at a time, not cumulative bytes written.
The output cannot simply be placed on a nested mount: GeoX rejects mount
crossings beneath the project root. Review stdout, stderr, temporary paths,
file descriptors and host crash-dump handling as part of the write boundary.
Likewise `cpu.max` bounds CPU bandwidth, not a cumulative CPU-seconds budget.
Implement and test the selected containment mechanism before release. This
review is evidence for that work, not approval of a release candidate.
