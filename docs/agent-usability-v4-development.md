# Agent workflow development: search and context

This work follows the [v3 Codex evaluation](agent-usability-codex-v3.md).
The frozen v3 broker, evaluator, trial and receipts are unchanged. The new
v4 components are a development profile and have not been evaluated on a
new held-out suite.

## Search handoff

The five v3 broker denials all involved `search`. Four values contained `=`
and one was empty. The existing CLI accepts textual search queries; the
evaluation broker's stricter regular expression stopped the session first.

The v4 broker accepts nonempty printable search text up to 256 UTF-8 bytes.
It passes the text as one process argument after `--`, with `--json` before
the terminator. Thus a leading dash or a string that resembles a shell
command remains a literal search query. No shell is used. Empty, multiline,
control-character and oversized values receive a bounded, actionable error;
the agent may correct the request. Other unsupported actions remain denied.
The broker does not rewrite punctuation or promise that a query will match.

Unit and live isolated-broker checks cover empty input, `=`, leading options,
shell metacharacters, Unicode byte boundaries, embedded controls, and recovery.
This changes the evaluation broker, not the existing GeoX CLI's search
implementation.

## Public transport comparison

The v3 trial showed large per-turn context usage: median reported input grew
from 7,620 tokens on turn one to 103,873 on turn ten among sessions reaching
those turns. The available data does not isolate the cause. A separate fake
local provider using short synthetic messages showed only modest growth in
request bytes over five turns; it does not reproduce the real provider's
reasoning or account context.

We compared two Codex transports on the same candidate build, v4 broker and
three public synthetic tasks. Each cell is one session; both modes passed
their task's one selected fixture on the first submitted program.

| Public task | Persistent thread: turns / input tokens | Fresh-thread replay: turns / input tokens |
| --- | ---: | ---: |
| Distance filter | 7 / 266,925 | 6 / 57,720 |
| UTC grouping | 7 / 270,774 | 7 / 69,358 |
| H3 regions | 9 / 444,835 | 8 / 80,120 |
| Total | 23 / 982,534 | 21 / 207,198 |

Replay used 78.9% fewer reported input tokens in this small comparison. These
are service-reported request totals, not billing amounts. The sessions used
the requested model alias; an immutable model snapshot was not verified.
They were public, were not independently isolated held-out comparisons, and
were not repeated. Their different action sequences and turn counts also
contribute to the difference. Do not generalize the percentage from these
three tasks.

The replay worker starts a fresh ephemeral Codex thread for each turn and
sends the complete preceding public broker feedback and actions in order. It
does **not** carry forward hidden model reasoning or other provider-side
session context. It rejects reused thread IDs and oversized histories rather
than silently dropping information. This changes the agent's working context,
so it is not equivalent to a persistent conversation and cannot be substituted
into the frozen v3 trial. Further testing on fresh tasks and an independent
review are needed before treating it as a production or gate-ready transport.

The [public comparison runner](../evals/agents/codex_transport_public_v4.py)
used the same broker for both modes and wrote private local reports. Its live
entrypoint is now disabled because native-tool isolation was not established;
it does not accept private task packets.

## Internal v3 evidence review

The [review script](../evals/agents/review_codex_v3_evidence.py) checked the
180 receipt hashes, projected packets, attempt markers, usage totals, pinned
scripts, distinct threads and replacement provenance. It confirmed 175
finished sessions and five broker denials, 28 unchanged original tasks and
two locally generated replacements. The reviewed aggregate grading report's
SHA-256 is
`a6d7abfb09872d277c99fc7ccbd1d78ae64a60986bc10fd85a3287824fe77a92`.

This is an internal consistency review. The original fake-provider probe
checked only the top-level tool field. A subsequent synthetic guest probe
found embedded `additional_tools` metadata, including an `exec` name, in the
initial and resumed inputs. A forced fake-provider call executed a harmless
JavaScript expression through `exec`. A separate fixed command test returned
an error that `tools.exec_command` was not a function; it does not prove
other actions were blocked. The CLI also reported `unified_exec` enabled.
The intended no-native-tools boundary was not established, so v3 is
exploratory evidence rather than a qualifying no-native-tools trial. The
real provider's complete tool inventory, immutable model snapshot and all
external actions were not independently verified. The two replacement tasks
were not independently authored. M4 remains open.

The expanded [synthetic metadata probe](../evals/agents/codex_tool_inventory_probe_v2.py)
was run in a guest namespace with a fake loopback provider and synthetic
credentials, using the same Codex executable hash recorded for the v3 trial.
Its sanitized result has SHA-256
`ae8876c45fd4a52656011b08a99afc90d6a545395f5f9bf59b73a3ead464e1b1`;
the probe source has SHA-256
`8eafec057e60c25a68a800a208466fbff876902ea7466a6407a91c57ec1d541b`.
The original v3 preflight did not examine this embedded metadata and must not
be reused as sufficient evidence for a new held-out trial.

The [controlled tool-call probe](../evals/agents/codex_tool_call_probe.py)
used a fake provider, synthetic credentials and a network-isolated guest. The
fixed-expression result SHA-256 is
`3e2826f0c929716c5383c06222e29ccfa567a86da0c2f9beaf0ea9e2f3773cfc`;
the fixed-command result SHA-256 is
`e210d2e4b8d656209952ec7e93294af6b4dc3c5d9db4661d274900ce57dcb0f4`.
The probe source SHA-256 is
`e344b7d70a37b30f7dc6e57a46f824ac6a1a78835b18a03da48ce090bbed2377`.
The new [tool gate](../evals/agents/codex_tool_gate.py) rejects embedded as
well as top-level tool metadata; it is a development check, not an attestation
of real-provider behavior.
