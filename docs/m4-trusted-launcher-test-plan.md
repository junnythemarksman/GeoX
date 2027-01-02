# M4 trusted launcher test plan

**The preview gate remains open.** The default [installer](install-linux.md)
and [Linux CI](ci.md) test successful execution through the private engine
and public entry refusal on an ordinary directory. The current installed
entry is designed to put its admission client inside the service; the
synthetic probe below exercises a separate test client. The installed entry
requires evidence at its exact revision.

## Checks available now

Run once from the checkout without a Rust build, mounts or user services.

```sh
(
  for suite in aggregate_parent trusted_launcher geox_bounded geox_preview_entry volume_preflight
  do
    timeout 60s python3 -I -B "scripts/test_$suite.py" || exit 1
  done
)
```

Only on a disposable Ubuntu 24.04 x86-64 guest with spare memory, user
systemd 255 and delegated cgroup v2 CPU, memory and PID controllers, run
the [synthetic probe](../scripts/check_trusted_launcher.py) once. It
deliberately triggers a group OOM in a 32 MiB workload. Each service has
a 15-second runtime limit.

```sh
/usr/bin/python3 -I -B scripts/check_trusted_launcher.py --live
```

Require exit zero and three JSON lines in order. Check `positive` for two
zero exits, `group-oom` for two SIGKILL exits and local group-kill events,
and `cancel` for a stop before release. Require three distinct units with
`service_removed=true`. The probe runs no GeoX binary or disk test.

## Instrumentation needed for the integrated entry

Use the candidate's documented trusted entry. Require the real admission
client, observer, Bubblewrap, CLI and worker under one fresh service from
launch. Review exclusions against the [whole-job requirement](m4-whole-job-resources.md),
including the trusted launcher, systemd manager and tools, final report
relay, caller redirection, logs and backing storage.

1. Independently verify the transient unit, marker, main PID, cgroup
   identities and process membership. Check caller and client mount
   namespaces and pinned project identity before sandboxing. Read back
   parent and workload limits before work and at teardown. Expect 512/448
   MiB memory, 64/56 tasks, group OOM off/on, zero swap and
   `cpu.max=100000 100000` in both.
2. Adapt the probe's bounded acknowledgement before subgroup removal.
   Keep the empty workload available for an independent final read even
   when the CLI dies. Save both groups' `memory.peak`, `memory.events`,
   `memory.events.local`, `cpu.stat`, `pids.events`, `cgroup.events` and
   `cgroup.procs` before work and after exit. Require zero task-limit hits.
   Record monotonic times, exit signals and manager outcome separately
   from the user report.
3. Confirm no surviving processes or service cgroup after each case.
   Stop only an identified test unit. Halt on uncertain cleanup. Missing
   membership or counters leaves the affected claim open.

## Candidate cases

Set `project` to the absolute mount root of a dedicated disposable ext4
device with internal journal. Check eligibility before copying fixtures.
Stop on refusal. Leave host protections unchanged.

```sh
python3 -I -B scripts/volume_preflight.py "$project" --max-bytes 1073741824
```

Run each case once with a fresh output name unless testing reuse. Allow
75 seconds per invocation including cleanup as an external test budget.
Record overruns as incomplete. Never retry publication automatically.

| Case | Required observation |
| --- | --- |
| [First-run](../fixtures/first-run/README.md) | Preview one row and publish for each of CSV and Parquet. Compare rows, counts, plan and file hashes. Require no preview writes and private output permissions. Repeat CSV preview in text mode and in one batch of four concurrent jobs with distinct units. |
| Join and compression | Expect two NE events in the [installer join](../scripts/install-linux.py). Adapt [compressed fixtures](../scripts/test-resource-limits.py) to the mount root. Check `fit` and `over` previews, then `file_fit` and `file_over` publications at 64 MiB and one byte over. Require fixture diagnostics and no publication on error. |
| Real group OOM | Prepare and hash one 32 MiB source following the [guest experiment](evidence/m4-guest-bounded-followup-0031c65.md). Keep production limits and OOM scores. Require live CLI membership, SIGKILL evidence, increases in workload-local `max`, `oom`, `oom_kill`, `oom_group_kill`, matching hierarchical parent events, no parent-local OOM and no publication. A pre-worker kill covers CLI pressure only. Verify worker membership separately during a scan. |
| CPU | Compare `usage_usec`, `nr_throttled` and `throttled_usec` across the compressed run. Claim throttling only for groups with all three deltas positive. Separate [reduced-quota synthetic evidence](../scripts/check_whole_job_enforcement.py). Bandwidth leaves cumulative CPU time unverified. |
| Storage | Check read-only preview, run writes confined to the project, descriptors, temporary paths and crash handling. Reuse a name, then try a fresh name with one bounded reserve leaving zero available blocks on the test volume. Require `GX-RUN-006`, unchanged prior inode, mode and hash, and no new files. Verify reserve identity before removal. Require off-volume refusal in both modes. Capacity bounds live space only. |
| Cancellation and timeouts | Cancel the launcher during a confirmed worker scan. Separately pause the worker for the fixture's 10-second timeout and verify `GX-RUN-004`. Independently exercise the 45-second service deadline and two-second stop timeout. Confirm each cause and no pre-publication output. |
| [Reporting](../spec/run.md) | Verify handled errors omit results. After linking, test a blocked pipe through the five-second delivery deadline and a separate interruption. Require status 125, discard partial reports and verify the complete file. Reject truncated, oversized and mismatched frames offline. |

## Release record

Pin one clean commit. Retain private raw results including failures, artifact,
fixture and driver hashes, guest freshness, kernel, versions and settings.
Run both [CI jobs](ci.md) once using their temporary build directories.
Verify installed checksums, skill, offline docs and quickstart on a fresh
supported host at that commit. Track [rights and history](m4-rights-review.md),
artifact notices, naming, security, privacy and remaining
[M4 approvals](m4-progress.md#release-gate) separately.
