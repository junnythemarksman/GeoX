# M4 incremental parity scope

This decision accepts the bounded editing-loop scope below for M4 preview
preparation. The selection mechanism is not a release-wide test runner, and
its results do not replace the full CI jobs or release-candidate review.

## Included

- The process-local Rust `geox::incremental::Session` caches syntax and
  static checks for a single project and trust boundary. The CLI itself is
  uncached. The tests compare cached and uncached results with fresh
  decode, parse, manifest load and semantic checks, including ordered
  diagnostics. First-run CLI checks and selected UTC and open-data CLI plans
  supply additional comparisons. The tests exercise all 47 tracked `.geox`
  files at the reviewed revision, including invalid grammar examples. Some
  project and fixture lists are explicit, so adding a program requires
  reviewing and updating the parity inventory; coverage does not expand
  automatically for every new file.
- `scripts/affected.py` offers three separate matrices: eight first-run
  preview cases, three ordered open-data cases, and five spatial open-data
  cases. Together the two open-data matrices cover the eight bundled
  open-data programs. Skips mean only that an identical dependency snapshot
  previously passed in the same running session.
- The 16 Python parity tests compare selected and clean rounds for case
  outcomes and error strings and check which cases rerun and why. Selected
  and clean rounds use the same per-case exercise oracles; they are not
  independent implementations and the test does not assert byte-identical
  reports. Tests include invalidation, failures, retries and repairs.

The exact matrices, dependency tracking, admission limits and operating
conditions are in the [incremental specification](../spec/incremental.md).
The host, toolchain and resource conditions must remain stable within a
session. Rebuild the CLI and worker from the same revision before testing
compiler changes. Selection cannot detect a stale build or every host change.

## Outside the selected scope

The affected runner does not run preparation or reference-generation
scripts, verify upstream snapshots, test GeoParquet export, or cover the
spatial edge and whole-job resource suites. It is not a general dependency
selector for arbitrary projects. A pass does not establish release-wide
incremental parity or correctness under concurrent project changes.

For release verification, run the full [Linux CI jobs](ci.md), including
first-run acceptance, open-data, UTC and spatial edge checks, and the install
job's format and resource checks, on the immutable release candidate. Run
any required preparation, upstream and rights checks separately. Do not
infer their success from an affected-test skip or from this scope decision.

## Evidence and release status

Both Linux CI jobs passed at immutable commit `056e98c6c6c62d781529a624f9f3f011bc8c937c`; see the
[review record](evidence/m4-review-056e98c.md). The committed changes from
that revision to `46912aa6f15657ace5beb0fd1b85ec6987f5c2ae` affect only
review documentation and agent-evaluation files, not the incremental
implementation, parity tests or their fixtures. This continuity is not a
fresh full-tree CI run or approval of a later release candidate.

On 2027-01-02, focused checks on the host at `46912aa` with documentation
edits in the working tree passed: eight Rust incremental integration tests
and all 16 Python affected-runner tests, with no skips. The matching CLI and
worker were built offline in a temporary target with incremental compilation
and debug information disabled. These checks do not replace both full CI
jobs on the release candidate.

This accepts the stated preview scope, not a promise of broad selection.
The remaining M4 gate items are tracked in [M4 readiness](m4-progress.md).
