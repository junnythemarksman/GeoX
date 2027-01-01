# Two-machine Ubuntu agent trial plan

This plan uses the **current PC as evaluator** and the existing **Ubuntu
24.04 Hyper-V guest as author**. The guest does not need to be reinstalled.
The evaluator creates the private cases; an installed local Ollama model in
the guest receives the public skill and one task at a time. Nothing here is a
completed trial or an M4 approval.

For the follow-up to the 256-token trial, the bundled version 3 collector
uses a **1,024-token output limit**. It keeps the public prompt, raw request
format, model seed, temperature and 4,096-token context of the earlier run.
Use the same model to compare this setting; sampled private cases are fresh,
so the two scores are not a controlled comparison on identical data.
The previous guest capture recorded `qwen2.5-coder:1.5b`, model digest
`d7372fd828518a4d38b1eb196c673c31a85f2ed302b3d1e406c4c2d1b64a0668`
and Ollama `0.40.26`. Check the preload output against those values; stop
and record any difference before choosing whether to proceed.

The [trial protocol](README.md#run-a-held-out-trial) and
[collector limitations](README.md#collect-local-completions) apply. The
task families, decision labels and H3 reference pool are public. Only the
freshly sampled executable cases can be withheld. This is not a test of
generalization to unseen task families. Do not use an existing pilot seed.

## Before starting

- Use the same immutable Git commit on both machines, with matching CLI and
  worker binaries on the evaluator. Record the full commit ID and a clean
  tracked working tree. An uncommitted change is not identified by the ID.
- The evaluator needs the [Linux installation prerequisites](../../docs/install-linux.md),
  cached Rust crates, the pinned DuckDB and the GEOS runtime. Initial
  dependency preparation needs network access. The evaluator must be able to
  run the existing scripted rehearsal before collecting model responses.
- The guest needs Python 3.11+, tar, `sha256sum`, and an **already installed
  local GGUF model** served by a trusted Ollama instance at
  `127.0.0.1:11434`. Record the exact model tag and service version. The
  collector supports this local service only; it is not a way to run Astra.
  It does not pull models or make tool calls. Install or download a chosen
  model before the offline trial if needed.
- Use separate evaluator and author storage. Do not mount or share the
  evaluator checkout, `.geox-private`, seed, cases, controls, generated
  inputs, expected answers or reports with the guest. Only the public bundle
  described below travels to the guest. The operator and Ollama service are
  trusted; record any limitation in verifying their behavior.
- On the guest, disable host shared folders, clipboard/file integration and
  guest networking during inference. Arrange a deliberate transfer of the
  public bundle beforehand and the private capture afterward; do not expose
  the evaluator directory as a shared folder. Confirm no host evaluator path
  is mounted or otherwise accessible from the guest. Record the VM settings
  and checks. The collector uses loopback, not the guest's network interface.
- Run the guest's model service as a **non-root account distinct from the
  checkout owner**. Verify that account and any inference subprocesses cannot
  read the guest checkout's evaluator modules or fixtures. On a systemd-based
  Ollama installation, `systemctl show -p User --value ollama` and
  `ps -eo user,pid,args | grep '[o]llama'` can help identify the service
  and runner accounts. Check the actual processes; an empty systemd `User`
  setting can mean root. Set the checkout path and service user below
  after identifying the account.

  To check the actual runner before going offline, preload the chosen local
  model with an empty request. Run this from the guest checkout after setting
  `MODEL` to the installed tag. This records the service version and model
  digest in terminal output and starts no trial tasks. Keep the output
  privately. Inspect the process list while the model is loaded.

  ```sh
  ( set -eu
    : "${MODEL:?Set MODEL to the installed local tag}"
    cd evals/agents
    python3 -B - "$MODEL" <<'PYTHON'
import sys
from collect_ollama_1024 import OPTIONS, api, local_digest

model = sys.argv[1]
print(api("/api/version")["version"], model, local_digest(model))
reply = api("/api/generate", {
    "model": model, "prompt": "", "stream": False, "keep_alive": "5m",
    "options": {"num_ctx": OPTIONS["num_ctx"]},
})
if reply.get("done_reason") != "load":
    raise SystemExit("Could not confirm model preload")
PYTHON
    ps -C ollama,llama-server -o user,pid,ppid,args
  )
  ```

  Confirm the service and runner identities before running these checks.

  ```sh
  export AUTHOR_REPO="$PWD"
  export SERVICE_USER='replace-with-actual-service-user'
  ( set -eu
    test -r "$AUTHOR_REPO/evals/agents/corpus.py"
    test -r "$AUTHOR_REPO/fixtures/spatial-alpha/h3-reference.json"
    test "$SERVICE_USER" != root
    test "$SERVICE_USER" != "$(id -un)"
    sudo -u "$SERVICE_USER" test ! -x "$AUTHOR_REPO"
    sudo -u "$SERVICE_USER" test ! -r "$AUTHOR_REPO/evals/agents/corpus.py"
    sudo -u "$SERVICE_USER" test ! -r "$AUTHOR_REPO/fixtures/spatial-alpha/h3-reference.json"
  )
  ```

  Every command above must succeed. A missing path also makes `test ! -r`
  succeed, which is why the owner-readability checks come first. Check all
  inference subprocess accounts as well, and inspect permissions and mounts.
  If Ollama runs
  under the checkout owner, as root, or can read these files, arrange a
  separate restricted service account and retest before proceeding. Do not
  assume that a new shell or a copied directory provides isolation. If this
  cannot be verified, the run is an exploratory pilot, not evidence of the
  independently isolated procedure.

The separation depends on a trustworthy hypervisor, OS accounts, model
service and operator. A hash cannot prove what an operator or model saw.
Record model configuration, context size, any limitations, and the isolation
checks before collecting answers. There is one answer per task, no feedback,
no repairs and no tools. Do not selectively retry or discard failed tasks.

## 1. Update the checkout on each machine

The plan and previous M4 review work must be pushed before the guest can
fetch them. On each machine, from its existing GeoX checkout, inspect local
changes first. On the guest, when on `main` with a clean tracked tree, fetch
and fast-forward; stop if Git reports a conflict or local changes need
attention.

```sh
git status --short --branch
test "$(git branch --show-current)" = main && \
  git fetch origin && git merge --ff-only origin/main && git rev-parse HEAD
```

Compare the full IDs on both machines and record them privately. These
commands do not clone another project. Do not overwrite or reset local work.
If the machines differ, stop until they use the same intended revision.

## 2. Prepare the private evaluator on the current PC

Work in the evaluator checkout. If dependencies are not cached, set
`GEOX_DEPS="$PWD/.geox-private/deps"`, then run `scripts/setup-duckdb.sh`
and `cargo fetch --locked --target x86_64-unknown-linux-gnu` with network
access first. The following uses a separate ignored build directory and a
new private trial directory, preserving the earlier trial's binaries. Set
`GEOX_DEPS` to a different absolute cache path if needed.

```bash
export GEOX_DEPS="${GEOX_DEPS:-$PWD/.geox-private/deps}"
export GEOX_DUCKDB_LIB_DIR="$GEOX_DEPS/v2.0.1"
export CARGO_TARGET_DIR="$PWD/.geox-private/evaluator-build-1024"
export RUSTC_WRAPPER=""
export TRIAL="$PWD/.geox-private/trials/isolated-$(date -u +%Y%m%dT%H%M%SZ)"
(
  set -euo pipefail
  umask 077
  scripts/setup-duckdb.sh --verify "$GEOX_DUCKDB_LIB_DIR/libduckdb.so"
  test -z "$(git status --porcelain --untracked-files=no)"
  cargo build --workspace --locked --offline
  mkdir -p .geox-private/trials
  python3 -B evals/agents/trial.py "$TRIAL"
  git rev-parse HEAD > "$TRIAL/revision.txt"
  sha256sum "$CARGO_TARGET_DIR/debug/geox" "$CARGO_TARGET_DIR/debug/geox-worker" > "$TRIAL/binaries.sha256"
  cp "$TRIAL/cases.sha256" "$TRIAL/precommit.sha256"
  chmod 400 "$TRIAL/seed" "$TRIAL/cases.sha256" "$TRIAL/precommit.sha256"
  python3 -B evals/agents/score.py "$CARGO_TARGET_DIR/debug/geox" \
    --rehearse "$TRIAL" > "$TRIAL/rehearsal.json"
  printf 'Private trial directory: %s\n' "$TRIAL"
)
```

The rehearsal uses scripted controls, not model answers. Stop if it fails.
The new directory must not already exist. Preserve the seed and the case
commitment privately, including if later collection fails. The commitment
detects case drift; it does not prove when it was made or who saw it.
`.geox-private/` is Git-ignored, but Git ignore is not an access-control
boundary and does not prevent an explicit force-add. Never commit this
directory. Keep the variable value for later shells by recording the printed
path privately; do not send it to the author environment.

## 3. Transfer only the public bundle

On the evaluator, create a public bundle from the prepared packets and the
same revision's skill and collector. The model receives these files only.

```bash
(
  set -euo pipefail
  mkdir "$TRIAL/public"
  cp -a "$TRIAL/packets" "$TRIAL/public/packets"
  cp skills/geox/SKILL.md "$TRIAL/public/SKILL.md"
  cp evals/agents/collect_ollama_1024.py "$TRIAL/public/collect_ollama.py"
  (cd "$TRIAL/public" && sha256sum SKILL.md collect_ollama.py packets/*.json > SHA256SUMS)
  tar -C "$TRIAL/public" -cf "$TRIAL/public.tar" SHA256SUMS SKILL.md collect_ollama.py packets
  sha256sum "$TRIAL/public.tar"
)
```

Transfer **only `public.tar`**, never its parent directory. Compare the tar
digest on the guest with the value displayed on the evaluator using a trusted
channel before extracting it. These checks detect changes in transit; they do
not authenticate a compromised machine or operator.

On the guest, substitute the path where the tar was received. Use a new
directory; do not extract over an existing one.

```bash
sha256sum /path/to/public.tar
```

After comparing that digest to the evaluator's, run:

```bash
mkdir "$HOME/geox-author-trial" && \
  tar -C "$HOME/geox-author-trial" -xf /path/to/public.tar && \
  cd "$HOME/geox-author-trial" && sha256sum -c SHA256SUMS
```

Stop on a digest mismatch. Do not transfer `seed`, `cases.sha256`, the
evaluator repository, fixtures, controls or reports to the guest.

## 4. Collect answers on the Ubuntu guest

After completing the isolation checks, disconnect guest networking and
disable host integration as described above. Check the exact installed tag
while Ollama remains available on loopback. Set `MODEL` to that tag; the
placeholder is not a model name.

```bash
ollama list
export MODEL='replace-with-installed-local-tag'
python3 -I -B collect_ollama.py packets SKILL.md capture --model "$MODEL"
```

The collector uses fixed settings recorded in `capture/collection.json`:
one fresh request per task, no tools, zero temperature and a 1,024-token
output limit. A model may hit that limit; keep and grade the partial answer.
No repair is supplied. A failed request is retained as missing, and the
collector exits nonzero after attempting the remaining tasks. Preserve the
capture and failure details; do not rerun or replace selected answers.
If collection fails before creating a capture, stop and retain the error.

The local model and trusted service can affect isolation and reproducibility.
The API token counts do not independently prove that the full prompt was
retained. Record the model tag and digest, service version, isolation checks,
collection settings, truncation and any failures. Do not claim a complete or
isolated trial if prerequisites could not be verified.

## 5. Return the capture and grade on the evaluator

On the guest, record these hashes. Transfer only the new `capture/` directory
back through the controlled channel, then compare its files with the guest's
hashes on the evaluator. Treat replies as private; do not push them to Git.

```sh
sha256sum capture/collection.json capture/replies.json
```

Place the received directory at `$TRIAL/capture` on the evaluator, without
overwriting an existing capture. Restore `TRIAL` and `CARGO_TARGET_DIR` if
using a new shell; substitute the privately recorded trial directory name:

```bash
export TRIAL="$PWD/.geox-private/trials/REPLACE_WITH_RECORDED_DIRECTORY"
export CARGO_TARGET_DIR="$PWD/.geox-private/evaluator-build-1024"
```

After comparing the transferred hashes, run:

```bash
(
  set -euo pipefail
  test "$(git rev-parse HEAD)" = "$(cat "$TRIAL/revision.txt")"
  test -z "$(git status --porcelain --untracked-files=no)"
  sha256sum -c "$TRIAL/binaries.sha256"
  sha256sum "$TRIAL/capture/collection.json" "$TRIAL/capture/replies.json"
  cmp "$TRIAL/cases.sha256" "$TRIAL/precommit.sha256"
  python3 -B evals/agents/score.py "$CARGO_TARGET_DIR/debug/geox" \
    --trial "$TRIAL" --collection "$TRIAL/capture" > "$TRIAL/report.json"
)
```

The scorer recomputes the case commitment and checks the capture, packets,
skill and collector hashes before grading. A nonzero exit or inconclusive
result is not a pass: retain the report, investigate and replay the same
frozen capture and seed. A completed report may still contain missing or
incorrect answers. Count every task and preserve failures.

Review the report before sharing; it contains hashes and timing information
but not raw answers. Keep the private seed, frozen capture and logs together
for replay. Record which isolation checks were actually performed. One model
run is limited evidence, not a release sign-off or a general accuracy claim.
Only after retaining the evidence, the dedicated build can be removed with
`cargo clean --target-dir "$CARGO_TARGET_DIR"`; this removes that entire
target directory, so first confirm it is the dedicated path above.
