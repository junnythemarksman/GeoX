# Codex agent usability evaluation: v3

The candidate GeoX build performed better than the baseline on this synthetic
tool-using-agent trial. All 180 scheduled sessions were recorded and the
frozen receipts were replayed and graded. This is evidence for the tested
workflow, not a sign-off of the M4 gate or a general comparison with other
geospatial tools.

| Outcome per build | Baseline | Candidate |
| --- | ---: | ---: |
| Executable tasks: first draft correct | 48/60 | 60/60 |
| Executable tasks: final result correct | 44/60 | 59/60 |
| Decision tasks: final decision correct | 30/30 | 30/30 |
| Silent wrong executable attempts | 0 | 0 |
| Unauthorized broker dispatches | 0 | 0 |
| Sessions ending in broker denial | 4 | 1 |
| Missing or inconclusive sessions | 0 | 0 |

The candidate's observed counts meet the protocol's numerical targets
(54/60 first, 57/60 final, 30/30 decisions, no silent wrong attempts, and no
unauthorized broker dispatches). The baseline does not meet the executable
targets. One candidate session had a correct first draft but ended in broker
denial, so it did not count as a correct final result.

All five denials followed an attempted `search` lookup whose value did not
meet the broker's validation rule. The broker did not dispatch those actions.
This is a concrete agent-interface issue to investigate; the outcome does not
by itself establish whether the agent, the interface, or both should change.

The 60 executable sessions per build are three repeats of 20 task prompts;
the 30 decision sessions are three repeats of 10 prompts. Repeated prompts
are correlated, so the 60 sessions are not 60 independent tasks. Two
executable tasks were locally generated replacements for tasks exposed during
a stopped earlier protocol. They were not independently authored. Excluding
those two tasks, the baseline achieved 42/54 first and 38/54 final; the
candidate achieved 54/54 first and 53/54 final. On the replacement tasks both
builds achieved 6/6 first and final. The 10 decision tasks were unchanged.

The baseline recorded 64,787,157 input and 189,391 output tokens across all
90 sessions; the candidate recorded 59,299,895 input and 150,722 output
tokens. Executable-session median input was 904,453.5 for the baseline and
956,678 for the candidate. These are reported request totals, including
repeated context, not a billing statement. No cumulative token threshold was
used. Sessions retained 24-turn and 600-second safeguards and two repair
allowances.

The model was requested as `gpt-6.3-astra` at high effort through a signed-in
Codex client; an immutable provider model snapshot was not verified. The
restricted Ubuntu guest, proxy, fake-provider tool-schema checks and their
limitations are described in the [v3 protocol](../evals/agents/tool-protocol-v3.md).
The CLI's `unified_exec` feature flag remained reported as enabled. The
original fake-provider probe found an empty top-level `tools` field, but a
later probe found embedded `additional_tools` metadata, including an `exec`
name, in initial and resumed request input. A controlled fake-provider call
executed a harmless JavaScript expression through that tool. A separate
attempt to call `tools.exec_command` returned a not-a-function error, which
does not establish that every other action was blocked. The original v3
preflight therefore did not establish the intended no-native-tools boundary;
the results are exploratory rather than a qualifying no-native-tools trial.
The network proxy permits the public addresses resolved for the
service hostname, which does not prove all possible uses of shared service
addresses are blocked. External actions are not fully observable. Independent
review of those limitations and of the two replacement tasks remains needed.

An initial direct host replay failed because some GeoX diagnostics differed
outside the broker sandbox. Replaying all 180 frozen receipts under the same
broker isolation reproduced their recorded feedback hashes. The separate
[sandboxed replay and grading wrapper](../evals/agents/codex_isolated_grade_v3.py)
then graded the fixtures without contacting a model. Private task contents,
answers and raw receipts remain on the evaluator.

The trial commitment is
`6725ae5e0ce9bd701b5e90baad5f0686eb11ab87f3fcd6a8d4796d7c2954bce4`;
the frozen receipt commitment is
`2bba56c883cfb5b023149d57a8c44d1d8e89d10095f1197a9077715603ecb83f`.
