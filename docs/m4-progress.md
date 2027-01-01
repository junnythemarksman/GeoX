# M4 preview readiness

**The preview remains blocked.** The M3 technical decision covers its
reviewed source and trusted-local Linux x86-64 profile. Subsequent changes
require verification. The [roadmap](../GeoX_ROADMAP.md#12-milestones-and-release-gates)
defines the M4 gate.

## Work in progress

- [Incremental static checks](../spec/incremental.md) provide a bounded,
  process-local Rust API with parity fixtures. The CLI remains uncached.
  Affected runtime-test selection and release-wide parity remain open.
- The [Linux installation workflow](install-linux.md) builds matching CLI and
  worker binaries into a new fixed prefix. Local smoke tests check the
  installed skill text and version pins, offline H3 docs, CSV and Parquet
  quickstart, missing-library handling and an optional GEOS join.
- The [agent evaluation harness](../evals/agents/README.md) has seven tasks,
  scripted controls and [raw local grading measurements](../evals/agents/smoke.json).
  Five first answers and all seven final answers passed. The controls include
  a deliberate silent error and a rejected program. Held-out model trials
  and comparative evaluations remain open.
- A [security and privacy review](m4-security-review.md) records the local
  trust boundaries and targeted regression evidence. Independent review
  and the responsible owners' release decisions remain open.
- The [rights and history review](m4-rights-review.md) documents the local
  dependency inventory, a history scan and outstanding owner decisions. It
  does not establish license clearance or availability of the project name.
- Both [Linux CI suites](ci.md) passed locally on a prepared WSL2 Linux
  x86-64 host on 2027-01-01 after integration. The test suite included
  332 Rust tests, formatting, Clippy, first-run and protocol checks, and
  scripted evaluation controls. The install suite exercised the release
  installation, UTC, vector, join and polygon-area fixtures. The
  [hosted workflow](../.github/workflows/ci.yml), dependency downloads and
  clean-machine setup still need verification on the candidate revision.

The Rust source aggregate used for the integrated runs was
`a3cd356299243af1854889952c79b818c3742937e14ef8b84c4d9ee5d51f0f97`:
hash each `.rs` file beneath `src` and `worker/src` in sorted path order,
then hash the resulting list. This is not an immutable release candidate and
does not cover non-Rust inputs. The working tree and its local Git history
also passed a Gitleaks 8.21.2 default-rule scan; scans cannot prove the
absence of secrets or cover unfetched refs and release artifacts.

## Release gate

Preview approval requires evidence for each item below.

- A fresh-machine installation and fixture quickstart for every advertised
  OS/CPU, with matching versioned documentation and CI.
- Incremental checks and affected tests that agree with clean runs, including
  invalidation and failure cases.
- A versioned evaluation corpus, held-out expected results and raw
  measurements from actual trials.
- Threat-model, privacy and denied-capability reviews, including red-team
  inputs within the supported scope.
- Ownership, name, namespace, license, dependency, data and public-history
  checks. Apache-2.0 remains a proposal. The project has no granted license.
- No critical known correctness or security issue in the supported scope,
  and no unsupported performance claims.

The existing CLI provides a bundled agent skill and offline documentation,
but their installation and version correspondence need release evidence.
The working tree contains uncommitted work, so a release candidate must be
identified by an immutable revision once the changes are reviewed. Fresh-host
results cannot be inferred from a fresh directory or home on an existing host.

See [M1/M2](m1-m2-gate-review.md), [M3](m3-gate-review.md) and
[worker isolation](worker-lockdown.md) for earlier decisions and limitations.
