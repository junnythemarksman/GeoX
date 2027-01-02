# Provisional bounded-entry review at `3d032e5`

The provisional local commit `3d032e5832b72ff8ae9a732d91987e600c42d204`
was tested on 2027-01-02. It was transferred as a verified Git bundle into
the existing Ubuntu guest checkout; it was not pushed during this review.

## Host CI

Both `scripts/ci-linux.sh test` and `scripts/ci-linux.sh install` completed
successfully from the commit on a prepared WSL2 Linux x86-64 host. The test
job covered the Rust workspace, the new launcher and supervisor unit tests,
first-run acceptance, five open-data examples, CSV edge oracles and 16
affected-test comparisons. Its standard agent-evaluator run skipped five
optional tests, and the independent H3 C comparison was not supplied. The
install job checked the internal engine and report schemas, the installer's
bounded-entry refusal on an unverified project, Parquet and spatial
conformance, GEOS and PROJ comparisons, and 14 resource cases. It did not
run a positive bounded entry on a dedicated volume.

## Ubuntu guest

The owner-provided Ubuntu 24.04.5 x86-64 Hyper-V guest, kernel
`7.0.0-56-generic`, systemd 255 and Bubblewrap 0.9.0 installed the candidate
with GEOS from cached dependencies. The installer built matching CLI and
worker binaries offline and completed its own smoke checks. The guest
installation occupied approximately 97 MiB. A mistyped scratch-directory
override caused the installer to use its temporary-directory fallback for
that build; the installer's temporary build was removed afterward. No clone
was made.

The candidate used a new 256 MiB loop-backed ext4 test volume. The owner had
allowed unprivileged user namespaces for the test; the guest's crash handler
was temporarily changed from the piped Apport handler. Tests therefore do
not establish behavior on an unchanged default guest or on independently
provisioned production storage.

The installed `bin/geox` entry point passed JSON and text previews, a durable
first-run publication and a no-overwrite retry. It rejected a malformed
program and an unverified project, and ignored a conflicting `GEOX_WORKER`
override. The bounded spatial join matched all 79 ordered reference rows.
A filled-volume attempt returned `GX-RUN-006` without replacing an existing
result or creating the requested file.

A pre-publication `SIGTERM` during an active worker returned 125, left no new
output and left no observed service cgroup. In a separate post-publication
case, a deliberately blocked report pipe and `SIGTERM` returned 125 while
leaving a complete owner-only output. A synthetic timeout case stopped the
internal CLI while its worker was active; the entry returned 125 after about
40.2 seconds, published nothing, and its service cgroup was removed. These
are individual timing cases, not a proof of every cancellation or failure.

A 32 MiB synthetic source produced status 125 under memory pressure without
publishing output. The sampled cgroup `memory.peak` reached 536,870,912
bytes and local counters showed `max=19` and `oom=1`; the last observed
`oom_kill` count was zero before the group disappeared. The sampled data does
not prove the final cause of exit. Earlier [separate memory evidence](m4-guest-bounded-followup-0031c65.md)
used a different OOM policy and is not a substitute for a definitive
candidate group-OOM measurement.

The follow-up volume was unmounted, its loop device detached, and the guest's
original crash setting restored. The test image and candidate installation
were retained; no `geox-bounded-*` service remained. The owner's user-namespace
restriction change remained in effect. Ad hoc guest drivers and complete raw
reports were not retained as a replayable bundle.

These results apply only to the named provisional commit. The bounded
service does not include the outer launcher, systemd manager, caller-side
report redirection or backing-store overhead in its resource budget. The
whole-job requirement, final rights and notice review, and final release
candidate remain open. Later changes require their own verification.
