# GeoX agent evaluation

The [paired tool protocol v1](tool-protocol.md) has its own 30-task
development corpus, single-session broker and private evaluator. It requires
an independent private suite and a trusted, isolated model adapter for actual
held-out comparisons. Scripted controls supply no evidence of model accuracy.
The one-shot pilots and collectors below remain a separate experiment.

In a separate public development check, two Astra high agents involved in
implementation each drafted the same H3 parent-count task, one with the
baseline CLI and one with the new interfaces. Both drafts passed static
checks on the first attempt. Neither was executed against data. The agents
had implementation context and were not independently isolated, so these
two checks do not estimate accuracy or demonstrate an improvement.

[Public prompts v1](prompts.json) cover five executable tasks and two decisions.
**Corpus v2** expands the independent H3 inputs while keeping the same
questions. The two exploratory model replies below used the earlier corpus
and an IR v4 build. Their `version: 2` identifies the report format.
Those reports predate the separate `corpus_version` field.
The [local pilot](#local-one-shot-pilot) covers all seven tasks; sampled
executable fixture instances were withheld from the prompts. Decision labels
are public. This same-host pilot did not meet the independently isolated
trial procedure below. Two later Ubuntu guest trials and their isolation
limitations are recorded in the [M4 reassessment](../../docs/m4-agent-evaluation.md).
Broader repetitions and comparisons across models remain future work.

For a two-machine trial using an Ubuntu Hyper-V guest and a local Ollama
model, follow the [isolated trial plan](ubuntu-isolated-trial.md). It specifies
what may be transferred and which isolation checks must be recorded.

## Local one-shot pilot

On 2027-01-01 the installed `sqlcoder:7b` GGUF model (Q4_0, Ollama 0.15.2)
scored **0/7**. The [grading report](pilot-sqlcoder.json) records each
attempt, including grading time and token counts. Its `collection_sha256`
identifies the [collection record](pilot-sqlcoder-collection.json) with the
model digest, options and prompt hashes. Both identify the same frozen reply
bytes by `capture_sha256`.

The [original v1 collector](collect_ollama_v1.py) is archived for review and
replay. Its SHA-256 matches the file used for the pilot. The published grade
comes from replaying the same frozen replies after tightening metadata checks.
Only grading times and the scorer digest changed. The scorer accepts v1 only
for the exact published collection record, including its collector and capture
digests. New collections use [v2](collect_ollama.py).

The [archived guide](archive/skill-ir5.md) preserves the exact reference
bytes used by these historical collectors. The current scorer accepts the
guide pinned by that SHA-256 or the current bundled guide and recomputes
every prompt hash. No reference is loaded from the capture. This replay
support changed the scorer digest. To reproduce the published SQLCoder
scorer bytes, use revision `056e98c6c6c62d781529a624f9f3f011bc8c937c`.
Collector bytes and historical reports are unchanged.

- All five executable replies began with JSON-like text. Preview rejected
  each one, including all five cases for `strict`. A separate static check
  on each answer exited 2 with `GX-PARSE-001`. No program reached data
  processing, so zero silent wrong answers gives no evidence of semantic
  correctness. Both decision replies also began with JSON-like text and
  failed the exact token check. No tasks were missing or inconclusive.
- Each raw completion received the same public skill (byte-checked against
  the IR v5 CLI) and one public JSON packet, in alphabetical task order.
  No previous replies, tool calls, diagnostics or repairs were supplied.
  The model sampling seed was 42 and temperature was zero. The service
  reported 2,323–2,393 prompt tokens per request within the 4,096-token
  context. Input truncation was not independently checked. Only `zones`
  reached the 256-token generation cap. Its partial answer was graded as
  received.
- The seven requests totaled 16,481 reported input tokens, 985 output
  tokens and 86,875 ms of wall time including any startup. The first request
  (`blocks`) took 73,056 ms. Other tests shared this host, and prompt caching
  may affect later requests. This single run cannot estimate typical latency,
  model accuracy or the effect of the skill.

The evaluator prepared and rehearsed fresh cases before collection. The
collector ran from a separate temporary directory containing only its script,
the public packets and the skill. The model received no evaluator seed, generated
inputs, expected answers, controls, evaluator paths or capabilities. The
collector used a loopback service on the **same trusted host**. No separate
machine, service filesystem sandbox or outbound network block was enforced.
The model had no tools. Isolation depends on the trusted collector and local
service. The task families, decision labels and generator are public. Only the
sampled executable fixture instances were withheld from the prompts. The seed
and replies were collected outside the checkout; a private local replay copy
is retained in the git-ignored `.geox-private/trials/sqlcoder-20270101/`
directory on the evaluator machine. It is not part of a clone or public
report. Public hashes alone cannot replay the grade, and the old seed must
not be reused for future trials.

## One-task pilots

On 2027-01-01 two fresh sessions of `gpt-6.3-astra` at high reasoning
effort each received a single task with no feedback or repairs.

- The [lengths pilot](pilot.json) used the complete task with shortened
  shared instructions omitting sorting, CRS and authorization conditions.
  The reply used an invalid pipeline separator and was rejected. A separate
  static check exited 2 with two `GX-PARSE-001` diagnostics.
- The [maps pilot](pilot-maps.json) used the exact shared instructions and
  complete task. The reply matched the clarification token. This decision
  required only a string comparison. It tests neither execution nor
  authorization enforcement.

**Six tasks were unattempted in each pilot.** The full-corpus denominator
in each report preserves those missing tasks. Neither pilot estimates overall
model performance. Both sessions were instructed to use no tools. Isolation
and tool use were not independently verified. Latency, tool counts and token
counts were unavailable. The evaluator sampled separate private seeds after
collecting the answers and graded with `--capture` and `--seed`. The decision
label is public and independent of the seed. Prompt and case digests identify
the evaluator corpus. The shortened prompt has no separate digest. Seeds
and captures were ephemeral, so these pilots cannot be replayed from the
reports.

## Reproduce the controls

[Raw control measurements](smoke.json) come from scripted controls on Linux
x86-64 with a local IR v5 debug build. The nine
attempts include two deliberate errors. A valid program indexes directly at
the coarser H3 resolution and silently gives different group counts. Another
references an unknown field. The seven final controls pass. Timing measures
only local grading. Decision timings measure string comparisons.

From the repository root, use Python 3.11+ and a [matching CLI and worker](../../README.md#run-the-example)
with the [GEOS join prerequisites](../../spec/spatial-join.md#runtime-and-verification).

```sh
python3 -B -m unittest discover -s evals/agents
python3 -B evals/agents/score.py target/debug/geox --smoke
```

The smoke run uses 32 zero bytes as its public seed. A mismatch exits
nonzero. Compare case outcomes across builds. Executable hashes and timings
can differ. Record the Python version for exact random sampling replay.

## Rehearse before collecting answers

Check the generated cases with [scripted controls](controls.py) on the
evaluator machine. This also tests the live worker and GEOS dependency.

```sh
trial="$(mktemp -d)/trial"
python3 -B evals/agents/trial.py "$trial"
python3 -B evals/agents/score.py target/debug/geox --rehearse "$trial"
```

`--rehearse` verifies the case commitment and packets, leaves `replies.json`
untouched and reports `kind: scripted_control`. On 2027-01-01 three freshly
prepared seeds gave the following results with the build in the smoke report.

| Case digest prefix | First correct | Final correct | Silent wrong | Rejected | Inconclusive |
| --- | ---: | ---: | ---: | ---: | ---: |
| `ddaf3ec9e197` | 5/7 | 7/7 | 1/9 | 1/9 | 0/9 |
| `2536c65dada3` | 5/7 | 7/7 | 1/9 | 1/9 | 0/9 |
| `788142ecaed1` | 5/7 | 7/7 | 1/9 | 1/9 | 0/9 |

Each rehearsal caught the same two deliberate errors as the public smoke
case. Grading the untouched captures with `--trial` then counted seven
missing replies in each. No model participated. The temporary seeds are
unpublished. Use the public smoke seed for exact case replay.

## Run a held-out trial

1. On the **evaluator** machine, outside the model workspace, create a private
   directory and a fresh seed before collecting replies.

   ```sh
   trial="$(mktemp -d)/trial"
   python3 -B evals/agents/trial.py "$trial"
   ```

   The command refuses an existing directory. It writes a random 32-byte
   seed, an empty capture, one packet per task and `cases.sha256`, a digest
   covering the seed, corpus version, packets, ordering requirements, generated file bytes
   and independent expected answers. Record that digest in the private
   trial log before collecting replies. The local check detects drift.
   It cannot establish when the files were created or who could see them.
   Use the original evaluator revision to replay older trials. A changed
   corpus invalidates the commitment even when prompts match.
2. Give a fresh session only the contents of one file from `$trial/packets`,
   with the agreed tool access. Keep the evaluator,
   checkout, fixtures, controls, seed and reports inaccessible. The operator
   can supply a static project for checking with `corpus.manifest(task)`.
   Permit no network, data access or publication. Supply equivalent offline
   docs and feedback across arms. Capture the first answer and up to two
   revisions based on static diagnostics. Never give hidden feedback during
   repairs or discard failed trials.
3. A trusted collector fills `$trial/replies.json` as one JSON object keyed
   by every task ID. Each value is an ordered array of zero to three attempt
   objects. Use an empty array for a missing reply. Each object has exactly
   these fields. The example illustrates the format with a blank reply.

   ```json
   {"answer":"","elapsed_ms":null,"tool_calls":null,"input_tokens":null,"output_tokens":null}
   ```

   Preserve the raw answer string. Record each attempt's incremental wall
   time including tools, tool count and token counts as nonnegative integers.
   Use null for unavailable values. Keep the collector's trial ID, model and
   version, sampling seed, budgets, tool versions, prompts, feedback and
   permissions in a separate private log. The agent supplies only answer text.
4. Freeze all replies before grading. On a trusted local host, run

   ```sh
   python3 -B evals/agents/score.py target/debug/geox \
     --trial "$trial" > "$trial/report.json"
   ```

   Before scoring, the evaluator verifies the exact packet list and contents
   and recomputes the case digest. Compare `cases_sha256` to the private log. The older
   `--seed FILE --capture FILE` mode skips that check and reports
   `checked_prepared_trial: false`. Keep the same private seed for paired
   comparisons. Version 2 reports include a seed
   digest, a SHA-256 digest of the exact capture bytes, hashes of the grading
   inputs and binaries, outcomes and metrics. They omit source, expected rows,
   raw CLI diagnostics and paths. Retain the seed and frozen capture privately
   for replay. Review reports before sharing. Digests can link private trials.

The generator and controls are public. Only fresh sampled instances are
held out, and only with the separation above. The two decision labels, H3
reference pool and task families are public and susceptible to memorization.
Reserve genuinely unseen tasks separately before making generalization claims.

## Collect local completions

For an optional single-attempt run, prepare and rehearse a trial as above.
Copy only [the collector](collect_ollama.py), the public `packets/` directory
and the matching [SKILL.md](../../skills/geox/SKILL.md) to a trusted inference
host. Use an offline host with an installed local GGUF model and a trusted
Ollama service on loopback port 11434. From the directory with those copies,
run the following command with the exact installed model tag.

```sh
python3 -I -B collect_ollama.py packets SKILL.md capture --model sqlcoder:7b
```

The collector uses the same fixed options as the local pilot, without
conversation context or tools. It sends the public reference and one packet
per request, uses a 180-second socket timeout and never follows redirects or
pulls a model. Tag checks alone cannot enforce offline service behavior. A
failed request leaves a missing reply and records an error in the private
log. The timeout applies to socket operations. A service that keeps sending
data can take longer. V2 rejects duplicate JSON fields, truncated HTTP bodies
with a declared length, responses over 1 MiB, answer text over 24,000 UTF-8
bytes and reported token counts beyond the respective configured limits.
Collection exits nonzero after the remaining tasks if any request failed.
Retain failures and never substitute a retry for a missing reply.

Freeze the new `capture/` directory and privately transfer its two files back
to the evaluator. Set `capture` to that directory. The evaluator leaves the
prepared trial's blank replies untouched.

```sh
sha256sum "$capture/collection.json" "$capture/replies.json"
python3 -B evals/agents/score.py target/debug/geox \
  --trial "$trial" --collection "$capture" > "$trial/report.json"
```

Compare the two hashes to `collection_sha256` and `capture_sha256` in the
report. The scorer checks the collector revision, skill, packets, prompt
hashes, generation options, attempt counts and exact reply bytes before
grading. These consistency checks cannot authenticate the operator, model
identity, measurements or separation. Keep the original private files and
case commitment for replay. Review any metadata before sharing it.

For the follow-up 1,024-token run, use the separate
[version 3 collector](collect_ollama_1024.py) and the
[two-machine instructions](ubuntu-isolated-trial.md). Its public bundle
names that file `collect_ollama.py`. It retains the earlier prompt and other
sampling options; the evaluator accepts both versions and preserves the
original 256-token trial for replay. A new seed means private cases differ
between runs, so changes in scores are not a paired comparison on identical
inputs.

## What a score means

The evaluator writes bounded GeoX source (8 KiB) to a fresh project and calls
only read-only preview with fixed arguments and a 20-second subprocess timeout.
Use operator-selected binaries, environment and regular files. Follow the
[trusted local limitations](../../docs/worker-lockdown.md). This script
does not isolate hostile clients. Captures are limited to 1 MiB.

The scorer checks complete rows with exact types and multiplicities. It checks
order where requested. The [H3 C vectors](../../fixtures/spatial-alpha/h3-reference.c)
supply independent cell and parent IDs for all four sign combinations,
both poles and both valid longitude endpoints. The strict case must also
reject values outside each end of both ranges separately with GX-DATA-001. Integer
centimetres test a metre threshold, repeated distances and values above
2^53. Integer division supplies UTC windows across midnight and leap day.
Points near the equator inside, outside and on a shared edge have hand-derived
multiplicities for two adjacent projected rectangles and a duplicate zone.
Decision matches check only the requested token. They provide no evidence
about real actions or enforcement.

First and final correctness use all seven tasks, including missing replies.
The executable and decision summaries also track submitted attempts and
repairs separately. Final uses the last submitted answer. A successful preview with an incorrect
result counts as silent wrong once per attempt. The scorer checks status,
diagnostic codes and phases, preview policy, completeness and row counts before
comparing answers. Worker failures, unexpected diagnostics (including warnings)
and inconsistent reports produce `cli_error`. Both worker and subprocess
timeouts produce `timeout`.
Either makes the attempt inconclusive. The scorer emits its report with
null attempt `ok`, null first and final correctness totals and a nonzero
exit status. Keep the original report, investigate and replay the same
frozen capture and seed. Report executable and decision results separately,
all failures, trial counts and uncertainty.
Separate grading cost from model latency and usage. Repeat across seeds with
identical budgets. Generic-error ablation and SQL or Python baselines remain
future work. Never pass other languages to this GeoX runner.
