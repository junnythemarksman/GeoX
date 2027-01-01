# GeoX agent evaluation v1

[Public prompts](prompts.json) cover five executable tasks and two decisions.
**No model trials or comparative benchmarks have run.** [Raw measurements](smoke.json)
come from scripted controls on Linux x86-64 with a local debug build. The nine
attempts include two deliberate errors. A valid program indexes directly at
the coarser H3 resolution and silently gives different group counts. Another
references an unknown field. The seven final controls pass. Timing measures
only local grading. Decision timings measure string comparisons.

## Reproduce the controls

From the repository root, use Python 3.11+ and a [matching CLI and worker](../../README.md#run-the-example)
with the [GEOS join prerequisites](../../spec/spatial-join.md#runtime-and-verification).

```sh
python3 -B -m unittest discover -s evals/agents
python3 -B evals/agents/score.py target/debug/geox --smoke
```

The smoke run uses 32 zero bytes as its public seed. A mismatch exits
nonzero. Compare case outcomes across builds. Executable hashes and timings
can differ. Record the Python version for exact random sampling replay.

## Run a held-out trial

1. On the **evaluator** machine, outside the model workspace, create a private
   directory and a fresh seed before collecting replies.

   ```sh
   trial=$(mktemp -d)
   head -c 32 /dev/urandom > "$trial/seed"
   ```

2. Give a fresh session only the shared instructions and one task object
   from `prompts.json`, with the agreed tool access. Keep the evaluator,
   checkout, fixtures, controls, seed and reports inaccessible. The operator
   can supply a static project for checking with `corpus.manifest(task)`.
   Permit no network, data access or publication. Supply equivalent offline
   docs and feedback across arms. Capture the first answer and up to two
   revisions based on static diagnostics. Never give hidden feedback during
   repairs or discard failed trials.
3. A trusted collector saves `$trial/replies.json` as one JSON object keyed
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
     --seed "$trial/seed" --capture "$trial/replies.json" > "$trial/report.json"
   ```

   Keep the same private seed for paired comparisons. Reports include a seed
   digest, a SHA-256 digest of the exact capture bytes, hashes of the grading
   inputs and binaries, outcomes and metrics. They omit source, expected rows,
   raw CLI diagnostics and paths. Retain the seed and frozen capture privately
   for replay. Review reports before sharing. Digests can link private trials.

The generator and controls are public. Only fresh sampled instances are
held out, and only with the separation above. The two decision labels, H3
reference pool and task families are public and susceptible to memorization.
Reserve genuinely unseen tasks separately before making generalization claims.

## What a score means

The evaluator writes bounded GeoX source (8 KiB) to a fresh project and calls
only read-only preview with fixed arguments and a 20-second subprocess timeout.
Use operator-selected binaries, environment and regular files. Follow the
[trusted local limitations](../../docs/worker-lockdown.md). This script
does not isolate hostile clients. Captures are limited to 1 MiB.

The scorer checks complete rows with exact types and multiplicities. It checks
order where requested. The [H3 C vectors](../../fixtures/spatial-alpha/h3-reference.c)
supply independent cell and parent IDs. The strict case must also reject
invalid latitude and longitude separately with GX-DATA-001. Integer centimetres
test a metre threshold. Integer division supplies UTC windows across midnight.
Equatorial points inside, outside and on a shared edge have hand-derived
multiplicities for two adjacent projected rectangles and a duplicate zone.
Decision matches check only the requested token. They provide no evidence
about real actions or enforcement.

First and final correctness use all seven tasks, including missing replies.
Final uses the last submitted answer. A successful preview with an incorrect
result counts as silent wrong once per attempt. The scorer checks status,
diagnostics, preview policy, completeness and row counts before comparing
answers. Worker failures, unexpected diagnostics and inconsistent reports
produce `cli_error`. Both worker and subprocess timeouts produce `timeout`.
Either makes the attempt inconclusive. The scorer emits its report with
null attempt `ok`, null first and final correctness totals and a nonzero
exit status. Keep the original report, investigate and replay the same
frozen capture and seed. Report executable and decision results separately,
all failures, trial counts and uncertainty.
Separate grading cost from model latency and usage. Repeat across seeds with
identical budgets. Generic-error ablation and SQL or Python baselines remain
future work. Never pass other languages to this GeoX runner.
