# M4 preview readiness

**The preview remains blocked.** The M3 technical decision covers its
reviewed source and trusted-local Linux x86-64 profile. Subsequent changes
require verification. The [roadmap](../GeoX_ROADMAP.md#12-milestones-and-release-gates)
defines the M4 gate.

## Work in progress

- Candidate `f84f61b` passed both complete Linux CI jobs and the installed
  bounded-resource checks on the prepared Ubuntu guest. The [candidate
  record](evidence/m4-review-f84f61b.md) identifies the exact revision,
  environment and limits. Earlier resource entries below describe the
  revisions they name, not the current implementation. Naming,
  redistribution and release decisions remain in the
  [rights review](m4-rights-review.md).
- A later [Codex usability investigation](agent-usability-codex-v3.md) improved
  on the earlier local-model pilot, but its measured runs did not establish
  native-tool isolation. They are exploratory evidence, not proof of a
  restricted autonomous-agent workflow. Human review remains required.
- A proposed [trusted-launcher test plan](m4-trusted-launcher-test-plan.md)
  separates synthetic containment checks from real GeoX, storage and final
  candidate evidence. Source-distribution credits and unresolved provenance
  are collected in an [incomplete notice draft](evidence/source-notice-draft.md).
- At [`96e1370`](evidence/m4-delegated-followup-96e1370.md), both Linux CI
  jobs passed and the installed bounded entry passed guest preview,
  publication, concurrency, cancellation and worker-timeout checks. The
  admission client at that revision remained outside the service cap, and the guest
  used modified settings. This does not close the whole-job or release gate.
- The later [opt-in trusted launcher at `36c2bea`](evidence/m4-trusted-launcher-36c2bea.md)
  exercised the client, observer and workload under one service on the guest,
  including a real CLI group OOM and a full-volume case. The default-entry
  integration was separately exercised in the [installed-entry review at
  `691adc2`](evidence/m4-installed-trusted-691adc2.md), including concurrency,
  CLI group OOM, cancellation, worker timeout and full-volume checks. These
  records do not constitute a final release approval.
- Both offline Linux CI jobs passed on a prepared host from the exact
  `13acc01` source export, before the current resource and rights changes.
  The [review record](evidence/m4-review-13acc01.md) includes the optional
  evaluator rerun and limitations. This is not the final release candidate.
- The [local review checks](evidence/m4-review-056e98c.md) passed both
  Linux CI jobs at immutable commit `056e98c6c6c62d781529a624f9f3f011bc8c937c`.
  The separate model pilot and rights review remain limited as described
  below. This prepared WSL2 run is not a fresh-machine test of that revision
  or approval of a release candidate.
- On 2027-01-01 both Linux CI jobs passed on a later working tree based on
  `b520763`. The test job included 352 Rust tests, 16 affected-test cases,
  CSV edge oracles and the example fixtures. The install job included 14
  resource cases, Parquet oracles, and the PROJ/GEOS spatial checks. The
  standard evaluator suite ran 32 tests with five optional skips; all 32
  passed separately with the optional libraries installed. This was a
  prepared WSL2 host, not a newly installed guest or immutable candidate;
  installation and review documents were edited during integration, so these
  jobs do not identify a single full-tree snapshot.
  The Rust source aggregate remained
  `0f097cc16c5056b2b4a9bf69d6910799885ec56b7aee3627e0bd6f2aaadcf5b2`;
  it does not cover test code or other inputs.
- **Fresh-machine installation: scoped acceptance.** The project owner
  confirmed that the Ubuntu 24.04.5 x86-64 Hyper-V guest was newly installed.
  The [installation and quickstart evidence](m4-clean-host.md#installation-reassessment)
  is accepted for commit `6018099b2f13263227740b4e5b76c29cc9592962` and
  its documented trusted-local profile. The eventual release candidate and
  any other advertised OS/CPU still need corresponding evidence. The active
  M4 installation profile is Ubuntu 24.04 x86-64.
- On 2027-01-01 both Linux jobs passed on Ubuntu 24.04.5 Hyper-V and
  GitHub Actions at `6018099`. The [guest verification record](m4-clean-host.md#ubuntu-2404-hyper-v-verification)
  covers the installed quickstart, independent H3 comparison, optional
  evaluator tests and the temporary AppArmor permission needed for the
  isolated retry. Guest freshness was subsequently confirmed by the owner.
- On 2027-01-01 both Linux CI jobs passed locally on the later working tree
  based on `0c1b48f`. The test job included 351 Rust tests, 14 affected-test
  tests, the open-data fixtures and CSV edge oracles. The install job checked
  the release build, Parquet oracles, twelve compressed-input and resource
  cases, and independent PROJ/GEOS comparisons. The Rust source aggregate,
  computed as described below, was
  `0f097cc16c5056b2b4a9bf69d6910799885ec56b7aee3627e0bd6f2aaadcf5b2`.
  These checks used a prepared WSL2 host; the working tree was not an
  immutable candidate. Five optional Python evaluator tests were skipped in
  the standard CI environment and passed separately with optional libraries.
- The [hosted Linux workflow run 53124176028](https://github.com/junnythemarksman/GeoX/actions/runs/53124176028)
  passed both `test` and `install` jobs for immutable commit
  `0c1b48f4fa4d3d5a266d52ae28210b6a1671b44d`. These fresh GitHub-hosted
  runner images are useful packaging and CI evidence. They precede the
  [user-managed Hyper-V test](m4-clean-host.md#ubuntu-2404-hyper-v-verification).
  Changes after that commit need their own verification.
- On 2027-01-01 both Linux CI jobs passed locally on the working tree later
  committed as `0c1b48f`. The test job included 349 Rust tests, all
  five open-data examples, CSV edge oracles and ten affected-test parity
  tests. The install job exercised the release binaries, Parquet oracles,
  six compressed-input limit cases and independent PROJ/GEOS checks. The
  Rust source aggregate, computed as described below, was
  `40b136f22c08cb3379f5cf0dd363eec6742aa164f77a4d65fc12e01b3c82a46c`.
  This prepared WSL2 host is not a fresh user-managed machine and the
  working tree is not an immutable release candidate.
- Commit `0c1b48f` added IR v5 non-null Float64 comparisons, proven
  deterministic ordering for additional scalar keys, and a bounded H3
  cache. Independent CSV and Parquet oracles exercise floating-point and
  ordering edge cases. The [cache experiment](../benchmarks/h3-cache.md)
  reports a workload-specific improvement, not general throughput.
- [Affected tests](../spec/incremental.md#ordered-open-data-tests) now cover
  eight first-run previews, three ordered USGS and weather programs and,
  with `--spatial`, five transit, boundary and join cases, including GeoJSON
  export. The static parity tests cover all 47 checked-in GeoX programs.
  Preparation, upstream data checks, GeoParquet export, spatial edge suites
  and release-wide incremental parity remain outside the selection matrix.
  The bounded preview scope is accepted in the [parity decision](m4-incremental-parity.md);
  release verification still requires the complete CI jobs.
- The [compressed-input and preview limit checks](m4-adversarial-review.md#compressed-input-and-preview-limits)
  exercise real workers with small Parquet inputs that expand to larger
  outputs, including the exact 64 MiB publication boundary. Sampled RSS
  and PSS do not establish whole-job resource bounds. The later
  [whole-job review](m4-whole-job-resources.md) records the control boundaries,
  a repeat of the 14 cases and the remaining aggregate-enforcement work.
- The [Ubuntu guest resource investigation](evidence/m4-guest-bounded-0031c65.md)
  exercised the experimental supervisor on a disposable loop-backed ext4
  volume at `0031c65`, including publication, storage exhaustion and
  cancellation. Some guest protections were temporarily changed; raw ad hoc
  test reports were not retained as a complete replayable bundle. The tests
  do not close the resource gate or verify the final candidate.
- A [guest follow-up](evidence/m4-guest-bounded-followup-0031c65.md) recorded
  local OOM counters for a real CLI process, a bounded join and one
  interruption after publication. The memory test used a different OOM
  policy from the experimental supervisor; production enforcement remains
  unverified.
- The default private installer routes its public `run` and `preview`
  entry point through the trusted manager and bounded supervisor, with no
  unbounded fallback.
  An explicitly requested developer installation retains the previous raw
  CLI. Internal engine tests and entry-point refusal checks do not establish
  successful bounded execution on a release candidate. The trusted manager
  and service manager remain outside the service limits.
- The [provisional bounded-entry review](evidence/m4-bounded-entry-3d032e5.md)
  records both Linux CI jobs and guest checks at `3d032e5`. The guest test
  used a disposable loop-backed volume and temporarily modified settings;
  the outer launcher and final release candidate remain outside that evidence.
- A [runtime comparison](../benchmarks/compare_geospatial.md) and a
  [programming-mistake experiment](../evals/agents/programming.md) document
  their baselines and limits. The evaluation corpus now covers valid
  negative coordinates and boundary points, and scripted rehearsals use
  prepared trials. A [local seven-task model pilot](../evals/agents/README.md#local-one-shot-pilot)
  recorded 0/7 with sampled executable cases withheld from prompts; decision
  labels were public. It shared the evaluator's host without enforced
  filesystem or network isolation. Independently isolated trials and broader
  comparisons remain limited. Two subsequent guest trials each scored 0/7;
  the [agent evaluation reassessment](m4-agent-evaluation.md) records their
  scope, evidence and isolation limitations.
- [Incremental static checks](../spec/incremental.md) provide a bounded,
  process-local Rust API with parity fixtures. The affected-test runner
  compares the selected cases with clean runs. The CLI remains uncached;
  broader test selection and release-wide parity are outside the accepted
  preview scope.
- The [Linux installation workflow](install-linux.md) builds matching CLI and
  worker binaries into a new fixed prefix. Local smoke tests check the
  installed skill text and version pins, offline H3 docs, CSV and Parquet
  quickstart, missing-library handling and an optional GEOS join.
- The [agent evaluation harness](../evals/agents/README.md) has seven tasks,
  scripted controls and [raw local grading measurements](../evals/agents/smoke.json).
  Five first answers and all seven final answers passed in scripted controls.
  Two exploratory one-task model pilots separately produced a syntax rejection
  and a successful clarification. The local full-corpus pilot is described
  above. The later guest trial results and the human-reviewed preview decision
  are recorded in the [reassessment](m4-agent-evaluation.md); broader
  comparative evaluation remains future work.
- A [security and privacy review](m4-security-review.md) records the local
  trust boundaries. Further [denial, privacy and resource checks](m4-adversarial-review.md)
  removed error text from worker failure replies and fixed failure to handle
  thread creation errors.
  The owner requires verified whole-job memory, CPU and disk limits before
  preview. Aggregate enforcement and release-candidate verification remain
  open; see the [whole-job review](m4-whole-job-resources.md).
- The [rights and history review](m4-rights-review.md) documents the local
  dependency inventory, a history scan and outstanding owner decisions. It
  does not establish license clearance or availability of the project name.
- Both [Linux CI suites](ci.md) passed locally on a prepared WSL2 Linux
  x86-64 host on 2027-01-01 after integration. The test suite included
  332 Rust tests, formatting, Clippy, first-run and protocol checks, and
  scripted evaluation controls. The install suite exercised the release
  installation, UTC, vector, join and polygon-area fixtures. The
  [hosted workflow](../.github/workflows/ci.yml) also passed both jobs and
  dependency bootstrap for commit `51163c47e80cd263b77a7df8066fd2fb6016e33d`
  in [run 53112955626](https://github.com/junnythemarksman/GeoX/actions/runs/53112955626).
  Each standard Ubuntu job used a fresh GitHub-hosted runner image. This is
  fresh-VM evidence for that commit on a preconfigured image, not a stock
  user-managed host. Later changes require their own hosted verification.

On the working tree used for the later integration, both Linux CI suites also
passed locally: 336 Rust tests, seven affected-preview parity tests,
13 evaluator tests, first-run acceptance and the installed UTC, vector,
join and area checks. Its Rust source aggregate, computed as described below,
was `cbfe664e7c5b331125ff051a24a310e648cb53266b2a6c35b6b34e3d28866464`.
Those changes are not part of the earlier hosted run; subsequent changes
require their own checks.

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
  OS/CPU, with matching versioned documentation and CI. Ubuntu 24.04.5
  x86-64 is accepted for the tested revision as described above; release
  candidate and additional advertised-profile evidence remain conditional.
- Incremental checks and affected tests that agree with clean runs, including
  invalidation and failure cases. Accepted for the [bounded preview scope](m4-incremental-parity.md);
  full release checks remain required.
- A versioned evaluation corpus, held-out expected results and raw
  measurements from actual trials. Accepted for the experimental,
  human-reviewed scope in the [agent evaluation reassessment](m4-agent-evaluation.md).
- Threat-model, privacy and denied-capability reviews, including red-team
  inputs within the supported scope.
- Ownership, name, namespace, dependency, data and public-history checks.
  The owner selected Apache-2.0; [LICENSE](../LICENSE) and package metadata
  record that decision. Third-party rights and notices remain to be reviewed.
- No critical known correctness or security issue in the supported scope,
  and no unsupported performance claims.

The existing CLI provides a bundled agent skill and offline documentation,
but their installation and version correspondence need release evidence.
Some recorded local checks used a working tree; the Hyper-V result names an
immutable tested commit. A release candidate must be identified by an
immutable revision and reviewed separately. Fresh-host results cannot be
inferred from a fresh directory or home on an existing host.

See [M1/M2](m1-m2-gate-review.md), [M3](m3-gate-review.md) and
[worker isolation](worker-lockdown.md) for earlier decisions and limitations.
