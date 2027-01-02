# Bounded-entry follow-up at `89691f6`

On 2027-01-02 the local candidate `89691f613d21cd97d87801a6a8c127cc08dca940`
was tested after the [earlier provisional review](m4-bounded-entry-3d032e5.md).
The candidate was transferred to the existing Ubuntu guest using a verified
incremental Git bundle; it was not pushed. Both `scripts/ci-linux.sh test`
and `scripts/ci-linux.sh install` passed from this exact commit on the
prepared WSL2 host. The standard evaluator suite had five optional skips,
and the independent H3 C comparison was not supplied. The install job's
positive runtime suites exercised the internal engine; its bounded entry
was checked for refusal on an unverified project.

The Ubuntu 24.04.5 x86-64 Hyper-V guest installed the candidate offline with
GEOS in a fresh fixed prefix. Its temporary Rust build was cleaned up. The
existing disposable 256 MiB loop-backed ext4 test volume was remounted
without overwriting its earlier outputs. The owner-authorized user-namespace
restriction was disabled and the guest's piped crash handler was temporarily
changed; these are not stock guest settings.

The installed `bin/geox` passed JSON and text previews, first-run publication,
a no-overwrite retry and off-volume refusal. The bounded spatial join matched
all 79 saved reference rows. A deliberately full stdout pipe caused the
launcher to return 125 after approximately 5.24 seconds without waiting for
its reader, while leaving the complete already-published output. A separate
active-worker timeout test paused the internal CLI; the launcher returned
125 after approximately 40.2 seconds, created no output and left no observed
service cgroup. Earlier `3d032e5` tests covered additional full-volume and
cancellation cases; those results are not automatically tests of this
candidate.

After the guest checks, the volume was unmounted, the loop device detached,
the original piped crash setting restored, and no `geox-bounded-*` service
remained. The test image and installations were retained. The user-namespace
restriction remained disabled at the owner's request. Complete raw guest
reports and ad hoc test drivers were not retained as a replayable bundle.

This is not final release approval. The bounded service excludes the outer
launcher, service manager, caller-side report destination and backing-store
overhead from its limits. The prototype remains a trusted-local workflow and
has not established the requested aggregate whole-job budget. Later changes
require their own verification.
