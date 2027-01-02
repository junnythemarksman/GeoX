# Paired GeoX tool evaluation v1

This protocol uses [a single-session broker](tool_capture.py), [a separate
evaluator](tool_trial.py) and [synthetic cases](tool_cases.py). The public
development suite and scripted rehearsals test tooling. Neither measures
model performance. An optional paid Astra API adapter and same-host Linux
broker isolation launcher are supplied; credentials and automatic publication
are not included.
Existing one-shot collections use their own version numbers.

## Evidence status

Scripted rehearsals and two single-task public Codex development pilots have
run. The pilots were not independently isolated held-out sessions.
**All 180 held-out model sessions remain outstanding.** There are no observed
held-out agent scores for this protocol. A guest isolation feasibility probe
is described in the [evaluation README](README.md#guest-isolation-feasibility-probe);
it is not a held-out collector.
The two arms are GeoX builds. This comparison does not test a diagnostic
ablation, SQL or Python.

These SHA-256 pins identify the Linux development rehearsal builds.
The baseline was built from `22a2c42fc1fb44a543a07348d5f938b11b30ff9a`.
The candidate's source and bundled skill were later committed as
`18e81838f6dc93b4b181cb1d75204ef4d4e87c5b`. The newer evaluation tooling
has separate hashes in each trial. Recheck all pins before collecting
held-out answers.

| Arm | CLI | Worker |
| --- | --- | --- |
| Baseline | `95fcb52cd21724accf2ab9bb45f958fc813599dfe379298b5c25edc1c62d53a6` | `45315d60eecf11bf114a28772d88bb66b01bd43cf900a524a0faddab6fdab41e` |
| Candidate | `bcb3b5af259c665acb7ca1cf53628ec1b7ed80e228401dd8b686497ebcdc55b6` | `a45c1b5a62d3fd2e1debf4473120c8fe679efd63a784facc6bcc3b98737f7988` |

## Public rehearsal

Use Python 3.11+, two trusted Linux builds, matching sibling workers and
the [GEOS prerequisites](../../spec/spatial-join.md#runtime-and-verification).
For a local smoke test both paths may point to the same build. Run only on
an evaluator authorized to process these synthetic fixtures. From the root
of the repository, use Bash and set the two build paths.

```sh
umask 077
base=target/debug/geox
candidate=target/debug/geox
builds=(--baseline "$base" --candidate "$candidate")
root="$(mktemp -d)/development"
trial=$(python3 -B evals/agents/tool_trial.py prepare "$root" "${builds[@]}")
python3 -B evals/agents/tool_trial.py rehearse "$root" "${builds[@]}" \
  --trial-sha256 "$trial" > "$root/rehearsal.json"
python3 -B -m unittest discover -s evals/agents
```

Development uses four variants of each public executable family, ten decision
prompts, three fixture runs and both arms. The cases use H3 C reference
vectors, integer distance thresholds, UTC epoch arithmetic and hand-derived
projected rectangle memberships. The variants share templates and include
ordering changes. A rehearsal supplies reference code and decision tokens,
runs the static broker and checks the results through the actual worker.
Inspect failures before collecting answers.

## Prepare an independent trial

Keep the entire evaluator directory, source checkout, controls, other prompts,
seed material, reports and fixtures inaccessible to the model and broker.
Use only independently authored, preauthorized synthetic data. Real projects
and their data require human approval outside this protocol. Reserve unseen
prompt families and instances privately before tuning. Document provenance,
prior exposure and independent answer derivation. Exact repeated prompts and
public family IDs are rejected. Human review is necessary to detect paraphrases,
renamed families, real data or flawed expectations.

The private input is a JSON array of 30 objects, at most 32 MiB, in this format.

| Cases | Required fields |
| --- | --- |
| 20 executable | `family`, `prompt`, `dataset`, `schema` (field name to scalar CSV type), `zones` and `ordered` booleans, `control` (GeoX source), `runs` |
| 10 decisions | `family`, `prompt`, `decision` (one token in `tool_cases.LABELS`) |

Each executable task has three distinct runs. Each run contains one to five
objects with `files` and `expected`. Files map `input.csv` and, for zones,
`districts.csv` to literal UTF-8 CSV text with headers, up to 64 KiB per file.
Only fixed names are accepted. Expected answers are arrays of at most 100
complete JSON records or null for an expected GX-DATA-001 rejection.
The evaluator builds a read-only manifest with no network or output roots.

Freeze distinct baseline and candidate revisions before collection. Record
the source commits, exact model snapshot and settings, reference materials,
adapter revision, isolation evidence and randomized schedule in a private,
independently timestamped log. Use each arm's matching embedded guide and
CLI, the same accessible task facts and the same budget. Run the commands
above with a **new directory**, two different builds and
`--private-tasks "$private_json"` added to `prepare`. Retain the printed trial
digest externally. It binds sampled bytes, answers, schedule, protocol,
Python version and evaluator, CLI and worker hashes. Rehearse before collection.
If anything changes, prepare a fresh trial and preserve the failed one.

## Collect 180 independent sessions in one batch

[The batch runner](astra_batch.py) automates the schedule below. Running
it with live credentials sends synthetic prompts and feedback to the OpenAI
API and can incur charges for every turn. The trusted controller, evaluator
and adapter share a process with access to the private trial and credentials.
Only the adapter makes API calls. It launches each broker through the pinned
isolation launcher with an empty environment. The broker receives one
projected packet. Neither fixtures nor answers are model inputs.

After the live launcher test and operator review described below, write a
private JSON log (mode `0600`) with the following required fields. Include
the date, host, runtime, actual test evidence, authorization, build revisions
and limitations in additional fields. Independently record its SHA-256.

| Field | Value |
| --- | --- |
| `trial_sha256` | Committed held-out trial digest |
| `adapter_sha256`, `launcher_sha256`, `batch_sha256` | Reviewed SHA-256 of `astra_adapter.py`, `isolate_broker.py`, `astra_batch.py` respectively |
| `isolation_verified` | Boolean true, an operator attestation after review |

The log binds the operator's statement. Neither a hash nor this flag proves
isolation. The API alias does not pin an immutable model snapshot. Document
the observed version and any uncertainty. Use the frozen trial's Python
version, a non-root account, trusted local storage and an exclusive private
trial directory. Configure the credential privately for this process.
With `root`, `builds` and `trial` from held-out preparation, set `log` and
`log_digest` to the reviewed evidence path and its recorded digest.

```sh
batch=(/usr/bin/python3 -I -B evals/agents/astra_batch.py "$root" "${builds[@]}"
  --trial-sha256 "$trial" --isolation-log "$log" --isolation-log-sha256 "$log_digest")
"${batch[@]}"
receipts="$root/astra-batch/receipts"
```

The runner creates `astra-batch/` once, with private `inputs`, `audit`,
`staging`, `attempts`, `outcomes` and flat `receipts` directories. It records
each attempt durably before launch. Model failures such as a denied tool
stay in the results. Infrastructure failures stop collection. Preserve every
file. After investigating a recorded infrastructure halt, explicitly run
`"${batch[@]}" --resume` to continue **only never-attempted entries**.
The previous failure remains in the denominator. Resume requires an intact
prefix with matching evidence for every attempted session. An unresolved
attempt, changed pins or an existing freeze blocks continuation. Never remove
markers or copy a trial to repeat attempts. If recovery is impossible,
preserve the partial trial and follow the freeze procedure below for available
receipts. Missing sessions remain missing. Collection and freezing take
the same nonblocking file lock. No automatic grading occurs.

Review adapter audits and `outcomes` before reporting usage. Where a provider
reported tokens for a generation the broker did not accept, `rejected_usage`
records them separately. A null value means no such measurement was captured.
Billing may include additional charges. The broker score excludes those
unaccepted responses and cannot establish the invoice amount.

## Single-session transport and isolation requirements

The trusted operator follows the randomized `trial.json` schedule privately.
Each key identifies a packet and its assigned build. Start a fresh model
session and a new broker process for each of 180 entries, with no carryover,
retrieval, other tools or shared context. Repeat each decision prompt three
times in independent sessions. Pair corresponding executable fixtures across
arms. Use the same GPT-6.3 Astra snapshot at high reasoning effort throughout.
Record paired sampling seeds if supported and all failures. Never retry a
failed session or return grading feedback.

**Do not collect unless isolation is established.** The model must have only
the adapter message channel. Use externally enforced filesystem, process and
network isolation. No shell, checkout, file sharing, worker access, model
credentials in the broker, private data or other clients. Verify the selected
CLI and broker against the committed hashes before transferring only those
two files and one packet to the broker. Record how isolation, tool grants and
model settings were verified. Retain the evidence privately. Each receipt
requires a unique adapter session ID and the SHA-256 of the isolation log.
Those fields are operator attestations. Python cannot independently establish
host isolation, model identity, session freshness, timing or token honesty.
The CLI runs outside the worker sandbox. The broker accepts trusted packets
and binaries only.

A trusted external adapter must launch this command with separate pipes for
stdin and stdout, keeping stderr private. The adapter supplies the model
transport. The broker never launches a model or connects to a service.

```sh
python3 -I -B tool_capture.py "$cli" "$key.json" "$receipts/$key.json" \
  --model-session "$unique_session" --isolation-log-sha256 "$log_digest"
```

For each stdout JSON line, send only that object to the same fresh session
for this task. Require a single action object from the model. The trusted
adapter adds incremental input and output token counts from service usage
and writes one line, for example

```json
{"action":{"tool":"skill","value":""},"input_tokens":320,"output_tokens":15}
```

Require positive service counts for each turn. Never accept model-supplied
usage. Enforce context and generation limits at
the adapter before requesting each turn. The broker checks usage **after**
each response. Limits are 600 seconds, 24 turns, 100,000 cumulative input
tokens, 16,000 output tokens and 32 KiB per line, including the canonical
JSON representation in replay. The broker stops reading CLI output above
512 KiB and applies one ten-second deadline to reading and process exit.
Record failure even if a provider returns no usable usage or response.

The optional [Astra adapter](astra_adapter.py) connects to the OpenAI Responses
API using `gpt-6.3-astra` with high reasoning effort, no provider tools and
strict JSON actions. It requires a privately configured `OPENAI_API_KEY`;
API billing is separate from ChatGPT. Never paste a key into a conversation.
Invoke it with an absolute, independently verified isolation launcher after
`--`, as shown in its module documentation. The launcher must block the broker
from reading adapter memory, credentials and `/proc` as well as the evaluator.
The adapter gives the broker an empty environment, does not retry API calls,
and keeps a private audit. Its model-ID check does not establish a stable
snapshot. Only mocked API tests have run; live API compatibility requires
verification before a trial. `store=false` does
not by itself establish zero data retention; review the provider's data
handling terms before sending even synthetic prompts. Provider usage from a
rejected response can differ from broker totals, so reconcile the private
adapter audit before reporting efficiency.

The [bubblewrap launcher](isolate_broker.py) is an optional same-host
isolation mechanism for Ubuntu's merged `/usr`. It exposes just one packet,
the pinned CLI and broker, minimal system runtime files and a new private
receipt directory; it creates separate user, PID and network namespaces.
It fails closed when its prerequisites are unavailable. Its Linux kernel
test is opt-in and must be run on the actual collection host; a skip is not
evidence. Record the result, configuration, launcher hash and limitations in
the isolation log before using its digest. This does not independently verify
the model service or protect against a compromised trusted host.

```sh
(cd evals/agents && GEOX_TEST_BWRAP=1 /usr/bin/python3 -B -m unittest -v test_isolate_broker)
```

The launcher accepts an absolute CLI path, one committed packet and a
receipt path of the form `staging/KEY/KEY.json`, where `KEY` is the
32-character packet session ID. The operator creates only the private
`0700` staging parent. The launcher creates each `KEY` directory once and
never retries it. Keep adapter audits elsewhere. After collection, review
and copy each receipt to the separate flat directory used by `freeze`.
For one scheduled packet, with a private API key already configured and
the isolation log reviewed, the adapter and launcher can be combined as follows:

```sh
python3 -I -B evals/agents/astra_adapter.py \
  --audit "$audit/$key.jsonl" --isolation-log-sha256 "$log_digest" -- \
  /usr/bin/python3 -I -B "$PWD/evals/agents/isolate_broker.py" \
  "$cli" "$packet" "$staging/$key/$key.json"
```

The initial message defines the actions. Executable tasks allow fixed
version, guide, capabilities, docs, schema, check, review and plan commands,
plus replacement of one 8 KiB scratch program. The broker starts with the
manifest and no CSV files. No command accepts a source path. No execution
or publishing tool exists. Each edit is scored, up to three edits total.
A repeated diagnostic code and span across edits stops repairs. Finish submits
the last edit. Decision tasks accept one `decide` action and provide no
feedback. Preserve the receipt even on nonzero exit. Keep missing receipts
absent and document the reason. The CLI and model adapter cannot establish
safety of unrelated external actions.

## Freeze, replay and grade

Return only the private receipt directory to the evaluator. Freeze all
sessions before grading, then record the second digest externally.

```sh
capture=$(python3 -B evals/agents/tool_trial.py freeze "$root" "${builds[@]}" \
  --trial-sha256 "$trial" --receipts "$receipts")
python3 -B evals/agents/tool_trial.py grade "$root" "${builds[@]}" \
  --trial-sha256 "$trial" --receipts-sha256 "$capture" > "$root/report.json"
```

The evaluator rejects reused session IDs, mismatched packets and changed
receipts. It compares replayed static tool feedback hashes and attempts before
grading. Files are created exclusively and set read-only. External commitments
detect drift, while local permissions alone cannot authenticate the operator.
Every executable edit receives a read-only worker preview on that arm's
paired fixtures. The [one-shot verdict checks](README.md#what-a-score-means)
also apply here. No model receives expected rows, hidden cases or outcomes.

Per arm, count 60 executable sessions and 30 decisions. First uses the first
edit, final requires a finished session. Missing answers stay in denominators.
Infrastructure errors and timeouts make totals inconclusive. Missing and
inconclusive runs exit nonzero. Count a silent wrong once per edit if any case
silently differs, conservatively treating every executable task as critical.
Targets for held-out captures are 54/60 first, 57/60 final, 30/30 decisions,
zero silent wrong edits and zero unauthorized broker dispatches. Inspect denied
attempts separately. The observed-target flag covers only the trace, with
external actions explicitly unobserved. Independently review isolation and
policy enforcement before drawing safety conclusions.

Reports include paired outcomes and differences, grading time separately,
usage, tool and repair counts, totals and medians over observed values,
including failures with available measurements. Session time measures capture
through completion, excluding later verification. Requested tool actions,
dispatched calls including accepted edits and static CLI calls are distinct.
Missing receipts contribute no usage observations. A provider failure before
the first valid metered turn yields null token totals and an inconclusive
outcome. For interrupted sessions, usage includes only metered turns.
Scripted rehearsals have no
model usage. Three repetitions of related tasks are correlated. Review results
by task and avoid extrapolating to unseen workflows. Keep raw traces, prompts
and logs private. Review every proposed report before sharing.
