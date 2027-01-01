# Which programming mistakes reach the result?

Both sets of handwritten solutions passed **5/5** executable tasks in
[prompts v1](prompts.json). On the public v2 fixture, **one of 15 paired edits**
changed whether the program returned an incorrect answer without an error.
Leaving coordinates in degrees for a join with projected polygons failed
GeoX checking. Shapely compared those numbers directly and returned wrong
counts. [Raw observations](programming.json) include the other fourteen
ties on this measure. The recorded GeoX run used IR v5.

| Outcome per edit | GeoX | Python with h3, pyproj and Shapely |
| --- | ---: | ---: |
| Rejected during GeoX check, before data access | 5 | No static checker tested |
| Rejected at execution after passing check, or on Python execution | 1 | 5 |
| Returned at least one silently wrong result | 9 | 10 |
| Still passed all cases | 0 | 0 |

| Change to a passing program | GeoX | Python |
| --- | --- | --- |
| Index directly at the parent resolution | Silent wrong | Silent wrong |
| Ask for a parent finer than the child | Static error | Runtime error |
| Omit the latitude presence guard | Static error | Runtime error |
| Drop observations with either coordinate negative | Silent wrong | Silent wrong |
| Swap x and y before H3 indexing | Runtime error | Runtime error |
| Request H3 resolution 16 | Static error | Runtime error |
| Use a different valid H3 resolution | Silent wrong | Silent wrong |
| Drop the valid longitude +180° after indexing | Silent wrong | Silent wrong |
| Exclude the exact length threshold | Silent wrong | Silent wrong |
| Use a tenfold smaller threshold | Silent wrong | Silent wrong |
| Use eight hours instead of seven | Silent wrong | Silent wrong |
| Use a zero-hour window | Static error | Runtime error |
| Skip the join projection | Static error | Silent wrong |
| Exclude the shared edge | Silent wrong | Silent wrong |
| Swap axes before projection | Silent wrong | Silent wrong |

For the H3 swap, a longitude of 179.99 becomes an invalid latitude. The
join swap stays in range. **Both stacks need independent example results**
to detect mistakes like these in-range swaps and the wrong spatial predicate.

### Two mistakes previously missed

The original resolution 2 pool contained only nonnegative coordinates and
omitted +180°. Dropping negative coordinates in `regions` or dropping +180°
after H3 indexing in `strict` passed both implementations. For each edit
we repeated the check with the [expanded H3 vectors](../../fixtures/spatial-alpha/README.md#h3-reference-vectors)
and the original vectors from `0c1b48f`, holding the programs fixed.

| Test | Original pool | Expanded pool |
| --- | ---: | ---: |
| Drop negative coordinates | 6/6 passed | 6/6 silent wrong |
| Drop longitude +180° | 6/6 passed | 6/6 silent wrong |

Each column uses two implementations and three seeds per edit, with one
byte repeated 32 times (0, 1 or 2). All four invalid-coordinate cases in
`strict` still passed for both pools. The table above the comparison uses
only the expanded pool with the all-zero seed.

## Reproduce

Use the [matching CLI and worker](../../README.md#run-the-example) with the
[GEOS runtime](../../spec/spatial-join.md#runtime-and-verification). From
the repository root on Linux x86-64, install benchmark-only dependencies
in a fresh environment. Only setup needs package access.

```sh
envdir="$(mktemp -d)/venv"
uv venv --python 3.12 "$envdir"
uv pip install --python "$envdir/bin/python" h3==4.5.1 pyproj==3.6.1 shapely==2.1.1 numpy==2.6.0
"$envdir/bin/python" -B -m unittest discover -s evals/agents
"$envdir/bin/python" -B evals/agents/programming.py target/debug/geox
```

The recorded run used the pyproj wheel with PROJ 9.3.0. Other builds may
bundle a different PROJ version. Compare the version fields, case digest,
outcomes and errors. Executable hashes can differ between builds.

## Method and limits

[The driver](programming.py) starts each edit from the final
[GeoX control](controls.py) and the corresponding Python implementation.
It applies one source replacement or one Python branch per edit. Only
fixed local code runs. Use trusted binaries. The language-independent
[fixture generator](corpus.py) reproduces identical CSV bytes from the
public 32-zero-byte seed. Input columns are read by name. Each arm uses
the same independent expectations described in [the scorer](README.md#what-a-score-means).
The two decision prompts have no executable implementation and are excluded.

Each run compares complete records, types, multiplicity and requested order.
The strict task has five cases in order (valid, latitude high, latitude low,
longitude high, longitude low). It requires an explicit invalid-coordinate
error on each invalid file. Python checks coordinate ranges before H3 calls.
An expected rejection counts as a pass. Any successful wrong result takes
precedence over a rejection on another case of the same edit. A timeout,
unexpected failure or failing control aborts the comparison. GeoX uses
`check` in a project with no CSVs and the existing read-only preview scorer.
Python runs directly, with explicit checks and library exceptions. Its polygon
reader handles the single-ring fixtures. No Python static checker, additional
CRS validation layer or policy sandbox was evaluated.

The edits are selected examples, with no frequency weights or random sample
of programmer errors. A Python application can add a CRS check. This experiment
does not estimate error prevalence, coding effort, speed or overall superiority.
Changing the edit mix can change the totals.

## How to test author productivity separately

Before collecting answers, freeze the tasks and [prepare a private trial](README.md#run-a-held-out-trial).
Keep the same fixture seed across arms, hide the evaluator, and record the
exact arm-specific instructions. Change only the required answer format and
the corresponding offline API references. Give both arms typed input schemas,
units, coordinate ordering, CSV conventions, polygon encoding, output and
error contracts. Supply a documented Python entry point for typed records
and an invalid-coordinate exception. Give GeoX a matching manifest.

Use fresh sessions for each task and arm, randomized order, identical model
build and settings, and paired sampling seeds where supported. Predeclare
the number of repeats and equal wall-time, token and tool budgets. Offer
the same public practice cases with equivalent feedback and at most two
repairs. Freeze answers before hidden grading. Use a separate isolated
Python grader with the same expected rows and error rules. This driver
cannot grade submitted Python. Never run model code in this process.

Report first and final correctness, silent wrong answers, missing replies,
failures, repairs, tokens and time by arm and task. Include failed attempts
in costs. Report paired differences and uncertainty across independent
repeats. Keep decision prompts and policy enforcement separate. No author
trials were conducted for this comparison.
