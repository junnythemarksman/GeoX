# M1 and M2 technical gate review

Date: 2027-01-01. The M1 and M2 technical gates are **accepted for trusted
local Linux x86-64 use** after reassessing the sandbox, snapshot and
fresh-output changes. This record is not a public-release, hostile-input
security, or architecture approval. The M0 architecture decision remains
proposed and requires separate review. Later M3 changes must not silently
invalidate these gate checks.

The earlier reviewed working tree consisted of commit
`0c6c4eb1e651ef4e0086728050cb1fb8b3b5a3da` plus the fixes and tests in this
change. Its source patch for `src/publish.rs`, `src/run.rs`,
`src/manifest/mod.rs`, `src/manifest/policy.rs`, `src/sql.rs`, `src/job.rs`,
`worker/src/fault.rs` and `worker/src/input.rs` has SHA-256
`b28780975614d2d9b22ff710d5d61045b16dfe2328db94aaacf725b004f1f435`
when produced by `git diff --binary --` with those paths in that order.
The sandbox and publication reassessment used the same parent commit and an
uncommitted working tree whose Rust sources under `src` and `worker/src` had
aggregate SHA-256 `1b96078889bab9d3861bad5fcba5f8a50e125b4b7ed723a3a69139ac084ea721`,
computed by sorting their paths, hashing each file and hashing that list.
Reassess the relevant gate if its implementation or assumptions change.

## Scope and result

| Gate | Decision | Evidence |
| --- | --- | --- |
| M1 compiler backbone | Accepted for the stated scope | Offline `check` and `plan` use the selected source and contained project manifest without scanning datasets; diagnostics, UTF-8 spans and semantic-plan preservation have tests. Empty schemas fail during static manifest validation. See [manifest tests](../tests/it/manifest.rs), [plan tests](../tests/it/plan.rs), [semantics tests](../tests/it/semantics.rs), [parser tests](../tests/it/parser.rs), and [formatter tests](../tests/it/format.rs). |
| M2 local vertical slice | Accepted for trusted local projects and data | CSV and Parquet fixture outputs and counts agree; capability, invalid coordinate, blocked path, worker isolation, limits, cancellation and output preservation were tested. See the [acceptance runner](../fixtures/first-run/acceptance.py), [sandbox tests](../tests/sandbox.rs), [path tests](../tests/it/run/path_resolution.rs), and [worker tests](../worker/src/tests.rs). |

The independent integrity review reopened these gates after reproducing an
output-path overwrite, an empty schema accepted before execution, and a
non-null field error reported as a generic runtime failure. A cross-review
also found broken dataset and policy-root links could resolve to a different
existing path. The fixes reject untraversable runtime paths, reject empty
schemas as `GX-MANIFEST-006`, and report required-field nulls as
`GX-SCHEMA-002`. Regression cases cover these failures and preserve existing
output. Retargeted dataset links are rechecked before publication.

The earlier publication review found that a newly requested destination could
have the same name as a generated staging file. Its fix skipped that name and
ASCII case variants. Runs now use unnamed staging and require a fresh output;
the formatter retains the earlier replacement mechanism.

## Verification

For the earlier reviewed working tree, on Linux x86-64 under WSL2 with Rust
and Cargo 1.95.0 and checksum-verified DuckDB 2.0.1, the following passed
offline after those fixes:

- Workspace tests: 3 library tests, 1 CLI unit test, 220 integration tests and
  34 worker tests.
- The full first-run acceptance runner, including CSV and Parquet cases.
- Four benchmark harness tests and five isolation-probe failure-path tests.
- The optional Linux isolation fixture probe, workspace Clippy with warnings
  denied, formatting and `git diff --check`.

An independent fresh build with cached dependencies and the fixture acceptance
suite also passed in a private network namespace. The first concurrent test
attempt shared a Cargo target directory between reviewers and failed due to
colliding test scratch paths; the isolated reruns passed. Use separate target
directories when running suites concurrently.

The later sandbox and publication reassessment passed offline with 10 library,
1 CLI, 222 integration, 6 sandbox and 37 worker tests. The first-run acceptance
suite, four benchmark tests, 18 malformed worker-protocol cases, eight
namespace-probe tests and the real namespace probe also passed. Three
independent 12-job publication races each produced one complete result and 11
refusals. Static commands were independently checked with no worker or DuckDB
linked. These observations apply to the reviewed environment, not every host.

After the first M3 forward-projection slice, the affected M1/M2 checks were
run again: 10 library, 1 CLI, 225 integration, 6 sandbox and 37 worker tests,
the first-run acceptance suite, four benchmark tests, 18 malformed protocol
cases, eight namespace-probe tests, the real namespace probe, Clippy and
formatting passed offline. The Rust-source aggregate calculated in the same
way was `b1d3fb662ed6bb8966f716fd6ac8e11cd20ae96e613f7de35071563b7b497fcb`.
IR v2 changes plan hashes and job protocol v6 requires a matching worker.
This does not accept the M3 gate.

## Limitations and follow-up

- The worker sandbox has been tested on this host, not independently audited
  as a hostile multi-user boundary. The optional namespace probe is a separate
  experiment. See [worker isolation](worker-lockdown.md#operating-system-isolation).
- Use trusted binaries, projects and data on a stable filesystem when a
  point-in-time input or fixed output-directory ancestry is required. The
  sealed copy can still combine bytes observed during concurrent modification;
  pinned output directories retain their identity if moved.
- Engine memory and worker reply limits are not whole-process limits. The
  later M3 implementation separately bounds encoded output files to 64 MiB;
  see the [current run contract](../spec/run.md). Publication links an unnamed
  file to a fresh name but directory crash
  durability is not guaranteed.
- Randomized parser tests are finite; there is no standalone coverage-guided
  fuzz campaign or hosted CI evidence in this review. Platform coverage is
  limited to the documented Linux x86-64 environment; clean-machine packaging,
  licensing and release review remain separate milestones.
- `Dataset` now retains its declared path in a private field. External Rust
  callers that constructed this type directly must adapt; this unpublished
  crate has no stability promise yet.
