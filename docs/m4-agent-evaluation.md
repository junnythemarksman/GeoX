# M4 agent evaluation reassessment

The owner selected an experimental, human-reviewed agent-assistance scope for
M4 preview preparation on 2027-01-02. The bundled agent skill can help users
consult GeoX documentation and draft programs; it is not evidence that an
agent reliably generates correct programs. People must review generated
programs and their assumptions, check and inspect plans with matching GeoX
binaries, and validate results against appropriate independent fixtures before
using them. Passing a static check or a test alone does not prove correctness.
Execution and data access still require the applicable authorization.

## Trial evidence

Two separately prepared, one-shot trials used an evaluator on the host and an
Ubuntu 24.04 Hyper-V guest as the model author. Both used
`qwen2.5-coder:1.5b`, Ollama 0.40.26, seed 42, temperature 0, a 4,096-token
context, the public skill and task packets, and no tools, feedback or repairs.
They used raw completion prompts and fresh sampled executable cases; the
public task families and decision labels were not hidden. Both captured all
seven replies, with no inconclusive grades.

| Trial | Evaluated revision | Generation cap | First and final correct | Missing | Capture archive SHA-256 |
| --- | --- | ---: | ---: | ---: | --- |
| 256-token | `e4b0da7e8f11cded405ea49fe9238c59d503b072` | 256 | 0/7 | 0 | `270fa9fb59b3a9349b245a9e43873dfb89befe30eedbf0978c2f411df71f11af` |
| 1,024-token | `46912aa6f15657ace5beb0fd1b85ec6987f5c2ae` | 1,024 | 0/7 | 0 | `0b67468d7da0c9d3ffdca48d10862412acc660be62bcda23f57cd76ed103832a` |

In each trial all seven answers reached the generation cap. All five code
answers were rejected, and both decision answers failed their exact-token
checks. These outcomes do not measure semantic correctness of working programs.
Different sampled cases prevent a controlled paired comparison between the
caps. The short samples do not estimate general model reliability or compare
GeoX against other languages.

The first guest screenshot showed a disconnected network interface and a
reported restriction on model-service access. Hypervisor sharing settings and
rehearsal completion were operator-attested; the evaluator could not
independently verify all host settings. Neither retained trial directory
contains a complete isolation verification log. The guest and evaluator were
separate environments on the same physical host. The process relies on a
trusted operator, hypervisor and model service. These limitations qualify the
isolation evidence.

Private trial directories under `.geox-private/trials/` retain the captured
replies, prepared cases, reports and associated measurements on the evaluator;
they are not included in the public repository. The archive hashes above
identify the copies received from the guest but do not themselves make the
grades reproducible. Preserve the private evidence without publishing sampled
cases, seeds or unreviewed replies. The [protocol](../evals/agents/README.md)
describes the corpus and grading.

Public development-only comparisons later tested alternative prompting and
models. A shorter reference improved formatting and the two public decisions
in a small comparison but neither code task passed static checks. The most
recent revised-reference comparison was reported by the guest; its archive
remains on the guest and has not been independently reviewed on the evaluator.
These development results are not held-out evidence and do not replace the
captured trial results.

## Decision and remaining work

For the selected human-reviewed preview scope, the corpus and recorded
held-out measurements satisfy the M4 agent-evaluation evidence item, subject
to preserving the private evidence and accurately disclosing these limits.
The roadmap does not set a numeric agent pass threshold. This decision does
not approve autonomous agent use, establish a release candidate's behavior,
or close M4. Reassess if the advertised scope or release candidate changes.

Broader independent comparisons and agent improvements remain future work,
not additional prerequisites implied by this evidence decision. Other M4
items, including incremental parity scope, whole-job resource review,
rights and notices, and candidate verification, remain open as recorded in
[M4 readiness](m4-progress.md).
