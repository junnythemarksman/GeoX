# Installed whole-job limits at `7d3e2a6`

On 2027-01-02 all 25 installed execution cases met their expected outcomes
at `7d3e2a6e14e560d14c480c419ee7e6c8448ce920`. Two additional synthetic
checks exercised aggregate CPU throttling and the stop timeout. The result
applies to the [trusted-local resource profile](../m4-whole-job-resources.md)
on a prepared Ubuntu 24.04.5 x86-64 Hyper-V guest. This is a resource
verification record for that revision. Release approval is separate.

## Method and scope

A Git archive of the build inputs, fixtures and supporting test scripts
retained the candidate commit ID. The guest verified the transferred archive,
installed offline into a new fixed prefix with GEOS, passed installer checks
and verified the installed checksum manifest before and after the run.
The guest used Linux 7.0.0-56-generic, systemd 255, Python 3.12.3 and
Bubblewrap 0.9.0. The compressed fixtures were generated with PyArrow 23.0.0
using [the repository helper](../../scripts/test-resource-limits.py).

This was an existing guest with
`kernel.apparmor_restrict_unprivileged_userns=0`. The test did not change
that setting. The guest's piped Apport crash pattern would ordinarily cause
refusal. The operator temporarily replaced it with a unique file pattern
while the launcher and service disabled core files. The cleanup trap restored
the original value. A byte comparison and SHA-256 check confirmed restoration.
A dedicated, newly provisioned 256 MiB loop-backed ext4 filesystem was
mounted with `nodev,nosuid,noexec`. The mount and loop attachment were gone
afterward. No default Ubuntu or fresh OS installation claim follows.

Each job had a distinct user slice containing both the manager scope and
the delegated service. The shared ceiling was 512 MiB memory, zero swap,
64 tasks and 100 ms CPU per 100 ms. The workload subgroup had 448 MiB and
56 tasks with group OOM enabled. The external driver checked manager
membership and the aggregate and scope limits on admission, and confirmed
service, scope and slice disappearance after every invocation.

Twenty-three invocations used the installed entry directly. Two used the
installed manager with in-memory observation hooks at its ready and drained
messages, allowing independent reads before the workload subgroup disappeared.
They covered the 64 MiB publication and CLI group OOM. The service, CLI and
worker files were unchanged. The observer compared group identities, limits,
process lists, memory peaks and events, CPU counters and task-limit events.
It pinned CLI and worker identities with pidfds during the successful scan.

## Results

| Cases | Observations |
| --- | --- |
| CSV and Parquet, four invocations | Both previews returned the expected H3 cell with two events. Both publications matched the fixture bytes and mode `0600`. Source, input and output digests, counts and the corresponding installed static plan hashes matched. |
| Text and four concurrent previews | All five returned the expected cell. The parallel jobs occupied distinct slices. |
| Malformed request, reuse and two off-volume requests | Missing limit returned 2 with `GX-CLI-001`. Reuse returned 5 with `GX-RUN-006` and preserved the inode and bytes. Both off-volume requests returned 125. |
| Blocked and interrupted reporting | The service had disappeared while the manager remained under the shared cap. A full pipe returned 125 after 5.49 seconds. A separate interrupt returned 125. Both output files were complete. |
| Spatial join | The projected zone NE contained two events. |
| Four compressed Parquet cases | The 4 MiB preview payload and 64 MiB publication matched their expected contents. One byte over each boundary produced `GX-RUN-004` and `GX-RUN-006` respectively. The successful publication had a recorded aggregate peak of 176,218,112 bytes at drain. |
| Group OOM | Parsing a deliberately invalid 32 MiB source reached the workload's 469,762,048-byte limit. The pinned CLI died by SIGKILL. Workload-local max, OOM, kill and group-kill counters rose. Hierarchical slice counters reflected the kill while slice-local OOM counters stayed zero. Exit 125 with no report or publication. This exercises the CLI before worker startup. |
| Cancellation, worker timeout and service deadline | Cancellation with a live worker returned 125. Pausing the worker produced `GX-RUN-004` after 10.38 seconds. Pausing the CLI, worker, client and observer produced 125 after 45.45 seconds. No output was published in these cases. |
| Full volume | A reserve reduced user-available blocks to zero and another block allocation failed with ENOSPC. Publication returned `GX-RUN-006` and left existing output inodes, modes and hashes intact. The driver verified the reserve's identity before removing it. |

The successful compressed publication did not trigger observable CPU
throttling. A separate synthetic test ran busy processes in the manager
scope and service under the candidate's common slice. The slice recorded
16 throttled periods and a 1,500,673 microsecond increase in throttled time.
An identified synthetic service that ignored SIGTERM received SIGKILL
after 2.09 seconds on an explicit stop. Both synthetic slices disappeared.

## Limits of the evidence

The initial dispatcher and scope request, OS service manager, caller-owned
report destination, host logs and backing-store overhead are external.
The quota controls CPU bandwidth and live filesystem capacity. It does
not meter cumulative CPU seconds or bytes written. Results apply to stable,
trusted provisioning and inputs. Interrupted reporting can follow publication.
Check the destination before any retry.

Earlier working-tree rehearsals exposed a missing CPU controller before
service start, an observer sampling before the service helper exited, an
unavailable fixture helper and a misleading silent comparison against
procfs. Those were corrected before the recorded run. Pausing only the
client and observer allowed a prior rehearsal to publish before its deadline.
The recorded pre-publication check paused the actual workload as well.

## Private evidence fingerprints

| Record | SHA-256 |
| --- | --- |
| Candidate source archive | `c84b8ef5e1343ab134f2510af5efddd44d6b863642c3a7e9bd551259caf076ef` |
| Installed checksum manifest | `0d69dcb1622ee6620a70e87cf6f2e328725a861863e5a82044030c855ab8638a` |
| Execution driver | `f143bfc60d4ead8db30ef8926430549d4673dccd89844251c73d9e0a827971c5` |
| Execution events | `b411acfcf6ddb98a9417333a204343c287cf45d5abc1009645924c54ba89a20c` |
| Publication counters | `d5ee05aa9db615c2f76ad6951b105691480c1881cf0d3073221e5d83452ad0d0` |
| Group OOM counters | `6641235573a757a80e656b23551b55d5cb721ee0a87d338fb36f765ec4e1165b` |
| Synthetic CPU result | `0d06a42b40679c32675033ecec2614d12009e2c4bfa526b0a1f8c5725d9b5b04` |
| Synthetic stop result | `3ea444d8ca9da1c1d51e58981c0105a63df2ad7f3bbfa3eff2ffbf788a096a3c` |
