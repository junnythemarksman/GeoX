# M4 whole-job resource review

**The public preview gate remains open.** On 2027-01-02 the owner required
verified whole-job memory, CPU and disk limits before preview. The trusted-local
Linux x86-64 profile places the trusted manager, its service commands, the
admission client, observer, workload and final relay under one job limit.
Initial setup and OS infrastructure exclusions are described below. The
whole-job requirement remains under review pending candidate evidence. This
project does not claim protection against hostile multi-user resource exhaustion.

The [trusted-launcher test plan](m4-trusted-launcher-test-plan.md) specifies
the separate evidence needed before a new invocation can satisfy this gate.

## Installed execution

The [default private installation](install-linux.md) routes `geox run` and
`geox preview` through the [trusted manager](../scripts/geox_trusted.py) and
[bounded supervisor](../scripts/geox_bounded.py).
Unavailable controls cause refusal without an unbounded retry. The Cargo-built
CLI, the private engine under `libexec/geox` and the explicit
`--developer-unbounded` installation bypass this supervisor.

Each execution invocation requests a new transient slice under `app.slice`
and a manager scope inside that slice in one systemd transaction. The scope
contains only the launcher PID at admission. The launcher waits for verified
membership and replaces its interpreter image before opening the project.
Moving a running process alone could leave its existing pages charged to
the caller. The new manager requests a service in the same slice with
`Delegate=cpu memory pids` and `DelegateSubgroup=client`. The target is
systemd 255 on Ubuntu 24.04.
The observer must find itself under the expected service in the user's
`app.slice`, read back the limits and establish the delegated subtree. The
caller and service must share a mount namespace and agree on the project
directory's device and inode. Equal pathnames alone cannot establish that
they see the same mounts or write permissions.

| Scope | Memory maximum | Swap | CPU quota per 100 ms | Task maximum | Group OOM setting |
| --- | ---: | ---: | ---: | ---: | --- |
| Shared slice, including manager scope and service | 512 MiB | 0 | 100 ms | 64 | `memory.oom.group=0` |
| Manager scope, including service commands and relay | 512 MiB | 0 | 100 ms | 64 | `memory.oom.group=0` |
| Parent service, including client, observer and workload | 512 MiB | 0 | 100 ms | 64 | `memory.oom.group=0` |
| Workload subgroup | 448 MiB | 0 | 100 ms | 56 | `memory.oom.group=1` |

The shared slice caps the two sibling groups together. Explicit scope
limits also make the controllers available before the service exists.
The manager checks group identity, membership, aggregate counters and
control values before releasing the final report. The manager scope has a
75-second runtime limit and requests a two-second stop timeout. The slice
uses `StopWhenUnneeded` so its cleanup can follow the last member's exit.
An external observer must verify that final removal.

The lower workload ceiling leaves
room for the observer to inspect a failed workload. It does not guarantee
observer survival. The internal CLI has a 40-second deadline within a
42-second workload wait. The manager sets a 45-second service runtime
limit and a two-second stop timeout with `KillMode=control-group`.

The observer checks the dedicated ext4 volume before and after execution.
The installed profile limits the device to 1 GiB. A helper starts inside
the service cap, joins the workload subgroup and verifies membership before
executing Bubblewrap. The internal CLI and worker inherit this placement.
The sandbox mounts the project read-only for preview and writable for run,
retaining GeoX's fresh-name publication checks. The observer checks for
remaining processes and uses the workload's `cgroup.kill` if needed.
Survivors invalidate the reply. The observer samples memory, CPU and task
counters before removing the workload subgroup. The normal CLI report does not
preserve these final counters as independent evidence of an OOM kill.

The observer validates the framed JSON result and renders text inside the
parent cap. The scoped manager pins the project directory, submits the
service, receives up to 8 MiB of report data and checks service removal
before forwarding the report. The initial command dispatcher and `busctl`
request, systemd itself, caller-side redirection, host logs and backing-store
overhead are outside the slice. No project contents or result data are
passed to `busctl`. The manager's 55-second service
wait and five-second report delivery timeout
cover separate phases. Cleanup can add time and uninterruptible kernel
waits may exceed a deadline. Exit 125 can follow publication or a partial
report write. Discard the report and check the destination before retrying.

The supervisor refuses piped or socket crash handlers. Linux
[core(5)](https://man7.org/linux/man-pages/man5/core.5.html) documents that
a pipe can receive a core even with a zero core size limit.
[execve(2)](https://man7.org/linux/man-pages/man2/execve.2.html) explains why
disabling dumps on the launcher alone cannot cover the programs it starts.
On the prepared Ubuntu guest, an isolated Python check observed the dumpable
flag change from zero to one across exec while the core size limit stayed
at zero. No crash was induced. The installer never changes host crash policy.

## Internal CLI and worker controls

These controls apply to the engine independently of the installed supervisor.

| Resource | Current control | Whole-job limitation |
| --- | --- | --- |
| Worker memory | The worker has a 4 GiB virtual address-space ceiling; DuckDB receives a 1 GiB memory setting. | Neither is an aggregate RSS or cgroup memory limit for the parent, worker and kernel. The parent can buffer replies and encoded records. |
| Input and output | A run has a 256 MiB input-copy ceiling; a preview has a 64 MiB ceiling. Reply, preview and encoded-output limits are separate; the encoded run output is capped at 64 MiB. Manifests may impose tighter policy. | Input size does not bound decompression, cumulative I/O or total filesystem use. The parent reads the program source outside the worker sandbox. |
| Time and CPU | The parent enforces the worker-exchange deadline. Preview caps it at 30 seconds; policy can narrow it. DuckDB is configured for one thread. | The deadline is not a full command deadline: checking, publication and reporting also take time. There is no whole-job CPU-time or CPU-bandwidth quota. |
| Processes and descriptors | Worker seccomp denies process and thread creation; worker descriptor and file-size limits apply. The parent stops and waits for its direct child on exchange errors. | These restrictions are not a whole-job process, descriptor or cumulative disk quota. A hard kill after output linking can leave a complete file without a success report. |

Worker launch, sealed copies, cancellation and other security boundaries are
specified in [worker lockdown](worker-lockdown.md) and [run](../spec/run.md).
The worker reads cgroup metadata. The internal CLI alone does not set up the
delegated service described above. Treat program sources, data, host and
binaries as trusted, and run only authorized work on stable inputs.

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

An earlier version of the opt-in [cgroup enforcement probe](../scripts/check_whole_job_enforcement.py)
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

## Earlier guest evidence

The [Ubuntu guest investigation](evidence/m4-guest-bounded-0031c65.md)
exercised preview, durable publication, no-overwrite, storage exhaustion
and cancellation on a disposable loop-backed volume under temporarily
modified guest settings. A [targeted follow-up](evidence/m4-guest-bounded-followup-0031c65.md)
covered one real CLI memory termination, one join and one interruption after
publication. A [private installation at `3d032e5`](evidence/m4-bounded-entry-3d032e5.md)
exercised the installed entry point, including a full-volume attempt and
cancellation.

At [`89691f6`](evidence/m4-bounded-entry-89691f6.md), the prepared Ubuntu
guest exercised JSON and text previews, first-run publication, no-overwrite,
off-volume refusal and a 79-row join. A blocked report pipe returned 125
after about 5.24 seconds with the already-published output intact. Pausing
the internal CLI during an active worker led to exit 125 after about 40.2
seconds with no new output or observed residual service cgroup. The guest
used a 256 MiB loop-backed ext4 volume and modified user-namespace and
crash-handler settings. These observations predate the delegated service
at `0a028cf` and establish no outcome for that revision.

The [delegated-service follow-up at `96e1370`](evidence/m4-delegated-followup-96e1370.md)
records a corrected concurrency race, installed-entry checks and controlled
guest cancellation and worker timeout. Its synthetic group-OOM evidence was
separate from an actual GeoX group-OOM observation, and at that revision the
external client remained outside the service limit.

The later [installed trusted-entry review at `691adc2`](evidence/m4-installed-trusted-691adc2.md)
records a real CLI group OOM, full-volume refusal and additional guest checks.
Its test fixture exhausted memory during source parsing, not during worker or
DuckDB execution. The external manager and relay remain outside the service.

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

Verify the shared slice, manager scope, delegated service and its workload
subgroup on the release candidate. Record `memory.peak`, `memory.events`, `memory.events.local`,
`cpu.stat` and `pids.events` while the groups exist. Correlate status and
counter changes with observed membership, empty groups and final removal.
Missing controls, counters or cleanup are inconclusive. Confirm that a
blocked final write remains under the shared cap and the outer slice and
scope disappear after manager exit. Initial launcher and D-Bus setup costs
remain separate from the budget.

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

The installed observer runs the volume checks under the service budget.
It requires matching trusted binaries and a host core-dump configuration
without a pipe or socket handler. The [supervisor tests](../scripts/test_geox_bounded.py)
and [entry point tests](../scripts/test_geox_preview_entry.py) exercise
synthetic cases offline. Successful execution and cleanup on a provisioned
volume still require independent release-candidate verification.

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
