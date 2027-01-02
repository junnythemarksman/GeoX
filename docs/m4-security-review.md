# M4 security and privacy review

This review covers a single trusted local operator on Linux x86-64. The
dated observations below apply to their stated revisions. Consult the
[release record](m4-progress.md#release-gate) for the candidate decision.

## Agent workflow review on 2027-01-02

The intended workflow lets an agent draft, check and repair programs.
A person reviews the analysis and authorizes real-data execution. The
[installed skill](../skills/geox/SKILL.md) describes that division of work.
The CLI cannot enforce human consent on a process that already has permission
to invoke it. Restrict the agent's own tools and access separately.

- [Discovery](../tests/it/discovery.rs) uses the bundled registry, diagnostic
  catalog and examples. The [skill command](../src/cli.rs) embeds the guide
  at build time. Ignore a project file that claims to replace it.
- [Schema discovery](../src/schema.rs) validates the manifest and returns
  the selected declaration. [Privacy tests](../tests/schema_privacy.rs)
  cover redacted manifest errors, link rejection and dataset and worker file
  access. A declaration can itself reveal sensitive field names. Review it
  before sharing any part with an external service.
- [Static review](../src/agent_review.rs) reads source and manifest. Exit
  zero can accompany a blocked plan. An unblocked plan still reports
  `unknown`, including authorization and semantic correctness. Check the
  actual bindings, policy and destination separately because the semantic
  hash omits those. Keep source, plans, diagnostics and results private.
- The [install CI check](../scripts/ci-schemas.py) compares the installed
  files to an independent list and checks copied content against the
  checkout. It requires the bounded launcher, excludes model collectors and
  guest probes, and compares the public static review with the synthetic
  fixture's executed plan. Positive execution there uses the internal engine.
  [Whole-job verification](m4-whole-job-resources.md) covers a separate
  boundary.

The [v3 Codex developer trial](agent-usability-codex-v3.md) relied on a
client whose embedded JavaScript tool proved callable in a controlled probe.
The absence of top-level tools did not establish isolation. The historical
measurements cannot support a claim that the model had no native tools or
that all actions were observable. Keep private task packets, model responses,
session logs and operator credentials out of distributed files. Never use
these development collectors as the access boundary for a real project.

## Bounded entry review on 2027-01-02

The [manager](../scripts/geox_trusted.py) requests a fresh user slice and
scope, checks its own placement and limits and replaces its process image
before opening the project. The execution service joins that same slice.
The manager checks both the service and workload at the admission and drain
handshakes. It requires a complete framed reply, successful service exit,
service cgroup removal and final slice checks before forwarding the report.
If a check fails, the installed entry has no fallback to unbounded execution.
On interruption it checks the transient service identity before asking
systemd to stop it.

The [manager tests](../scripts/test_geox_trusted.py) cover missing placement,
incorrect membership, limit mismatches, counter loss, interrupted delivery
and refusal to stop a different service. They use simulated controls. A live
observer must verify the kernel limits and the removal of the scope and slice
after the manager exits. Initial dispatch and scope creation, the host
service manager, caller redirections and host logs stay outside that scope.
A service failure or blocked relay can follow a successful publication.
Discard incomplete reports and inspect the authorized destination before
any retry. See the [resource review](m4-whole-job-resources.md) for the
evidence and remaining limits.

## Original review on 2027-01-01

The following trust boundaries and local checks describe the earlier working
tree. They precede the installed resource supervisor and the agent commands
reviewed above.

### Trust boundaries

- **Installation.** The [installer](../scripts/install-linux.py) depends on a
  trusted checkout, build environment, toolchain, cache, system libraries and
  destination parent. The [bootstrap script](../scripts/setup-duckdb.sh)
  checks the archive before extraction and the shared library against pinned
  SHA-256 values. The installer verifies the copied library and builds offline.
  Local checksums cannot authenticate the source or detect changes at launch.
  Keep the prefix private and fixed. This review used an existing verified
  library and did not test downloading or a fresh host.
- **Project.** Review generated programs, dataset bindings and requested roots
  against the operator's authorization. The [local grant](../spec/manifest.md#policy)
  covers the project, so keep unrelated files and hard links out of it.
  The parent CLI, manifest and source reads, formatting and installer run
  outside the worker sandbox. Static checks confer no permissions. Scope
  incremental sessions to one project and trust boundary because source,
  manifest bytes and diagnostics may remain in memory.
  On Linux, manifest loading pins and verifies the project and manifest before
  reading; it relies on trusted `/proc/self/fd`. Nested targets also require
  `openat2` and cannot cross mount points below the project. Concurrent writes
  to the same file can still produce a mixed read. See the
  [manifest contract](../spec/manifest.md#paths).
- **Worker.** Use matching trusted binaries through the CLI. The launcher
  pins inputs, restricts file access and denies worker networking even when
  requested. DuckDB disables automatic extension loading before staging and
  locks down external access before evaluation. The parent trusts the worker's
  reported digests. The [sandbox limits](worker-lockdown.md) leave metadata
  visible, permit mixed-time copies during concurrent edits and do not bound
  whole-job resource use. Use stable authorized inputs, including both sides
  of a join. Hostile tenants and arbitrary untrusted binary files are outside
  the supported profile. The [whole-job resource review](m4-whole-job-resources.md)
  describes the available controls and the remaining aggregate limits.

### Handling location data

Treat plans, diagnostics, worker traffic, previews and outputs as sensitive.
Plans can include literals, zones and policy roots. A preview processes full
inputs and displays records. Treat instruction-like strings in data as inert.
Run manifests expose schemas, counts, timing and linkable fingerprints, even
for files containing undeclared columns. The bundled worker omits internal
error text from failed protocol replies, and the CLI also suppresses it.
Avoid logging the private protocol; a different configured worker is trusted.

Use synthetic fixtures for shared tests. Before using real data, establish
authorized fields, aggregation thresholds, recipients and retention for all
copies, including stdout and reports. Sparse cell and time combinations may
identify individuals. GeoX supplies no anonymity or suppression guarantee.
Use a private output directory and check permissions before sharing. On Linux
[`run` now requests mode `0600`](../src/publish/fresh.rs) for every result
format, including during staging. Previously it requested `0666`. The umask
or directory ACL can restrict owner access further. This change leaves
existing files and redirected stdout untouched. Directory entries, reports
and previews still need protection.

### Ubuntu 24.04 reassessment

On 2027-01-01 the following checks passed offline on a prepared Ubuntu
24.04.5 x86-64 WSL2 host with Rust 1.95.0, DuckDB 2.0.1, GEOS 3.12.1,
Python 3.12.3 and PyArrow 23.0.0. The working tree was based on
`b5207630d5d3b21beb12b3134b4455aceea126d5`. The tracked CLI and worker
source, Cargo manifests and lockfile, installer and DuckDB setup script
matched the [fresh guest revision](m4-clean-host.md#installation-reassessment)
`6018099`. The additional spatial privacy assertions below ran locally
with matching debug binaries. They postdate the guest run.
Use the [CI prerequisites](ci.md#repeat-on-a-prepared-host) and set
`GEOX_DUCKDB_LIB_DIR` to the verified library directory.

```sh
unset GEOX_WORKER
export RUSTC_WRAPPER=""
scripts/setup-duckdb.sh --verify "$GEOX_DUCKDB_LIB_DIR/libduckdb.so"
cargo build --locked --offline -p geox -p geox-worker
cargo test --locked --offline -p geox --test sandbox
cargo test --locked --offline -p geox-worker tests::lockdown
cargo test --locked --offline -p geox --test it agent_skill
python3 -I fixtures/first-run/acceptance.py "${CARGO_TARGET_DIR:-target}/debug/geox"
python3 -I scripts/test_install_linux.py
python3 -B fixtures/spatial-alpha/check_join.py "${CARGO_TARGET_DIR:-target}/debug/geox"
python3 -B fixtures/spatial-alpha/vector.py "${CARGO_TARGET_DIR:-target}/debug/geox"
```

- Ten [launcher cases](../tests/sandbox.rs) covered denied sockets,
  sibling files, extra descriptors, worker environment, process lifetime,
  input pinning, file limits, nested manifest paths and fail-closed setup.
  Five [worker cases](../worker/src/tests/lockdown.rs) covered remote reads,
  extension installation, FIFO rejection, snapshot size and failure redaction.
- The [first-run suite](../fixtures/first-run/acceptance.py) exercised a
  network request in a manifest, instruction-like text in a CSV, a projected
  record, an undeclared field and a malformed trailing row. Both execution
  modes denied network access in the effective policy. Selected text survived
  only in the expected records. Markers stayed out of execution metadata and
  failures, stderr stayed empty and failed execution published no records.
  This checks CLI behavior only. Agent behavior requires separate evaluation.
- The [join suite](../fixtures/spatial-alpha/check_join.py) marked both
  GeoParquet point names and CSV zone labels. The selected values appeared
  in the preview row and published records. Execution metadata and errors
  omitted both markers and input filenames. Both commands rejected a combined
  input one byte above policy and four invalid zone files without returning
  results or creating files.
- Across 95 [vector checks](../fixtures/spatial-alpha/vector.py), every
  successful JSON, GeoJSON and GeoParquet publication had mode `0600` with
  a zero subprocess umask. Both spatial suites required empty stderr.
- The bundled skill test passed. Six installer and setup tests passed,
  covering invalid prefixes, existing paths, nonregular and incorrect libraries,
  cache conflicts and skill-version mismatches.

The [resource checks](m4-adversarial-review.md) distinguish file limits
from observations of process memory and CPU. Neither those observations
nor the worker limits establish a whole-job quota. Before release, repeat
these checks on the identified build, complete
independent adversarial input and resource testing, review dependency and
distribution provenance and obtain the responsible owners' security and
privacy decisions. No approval or hostile multi-user isolation is implied.
