# Working with Locyx

For Locyx programs, read `geox agent skill` or its [source](skills/geox/SKILL.md). Use the
CLI and worker built from the same revision. The [build instructions](README.md#run-the-example)
explain the local dependencies.

For compiler changes, check the [grammar](spec/grammar.ebnf), [type rules](spec/types.md)
and [builtin registry](src/registry.rs). Keep the [logical plan](spec/plan.md),
[manifest policy](spec/manifest.md#policy) and [run report](spec/run.md) consistent
with the [first-run contract](spec/first-run.md). The roadmap also describes future work.

`cargo test --locked -p geox` exercises the compiler. For end-to-end checks with
both programs built, follow the [synthetic fixture instructions](fixtures/first-run/README.md#running-the-cases).
