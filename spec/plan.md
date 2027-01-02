# The logical plan

`geox plan <file>` runs the same static checks as `geox check` and prints the logical plan of the program. It needs the `geox.toml` in the current directory and never opens the data, so the data file can be absent. A program that fails a check gives the errors of `geox check` and no plan.

With `--json` the report has a `plan` field. The [IR version 5 schema](schemas/ir-v5.json) defines its shape. A plan approves nothing and gives no estimates.

`geox agent review <file> --json` uses the same static checks and IR to emit
an [agent review](schemas/agent-review-v1.json). It reports the output
schema, semantic hash, effects and each known `unspecified` execution blocker
in node order. Its status is `blocked` when blockers exist and `unknown`
otherwise: neither status establishes authorization, dataset availability,
runtime behavior or the semantic correctness of the requested analysis. The
summary omits source literals, inline geometries and policy roots. It does not
open dataset files. Static-check diagnostics retain their existing contract.

Version 5 defines [non-null Float64 comparisons](types.md#float64-comparisons),
[String and Bool order](types.md#string-and-bool-order) and
[sorting complete rows](types.md#deterministic-sorting). It removes `value_order`.
Only Float64 grouping and sorting still list `nan_comparison`. The IR version
enters the semantic hash, so even unchanged programs have new hashes.
Consumers must reject unknown versions and regenerate plans before comparing
hashes across this change. The [version 4](schemas/ir-v4.json),
[version 3](schemas/ir-v3.json), [version 2](schemas/ir-v2.json) and
[version 1](schemas/ir-v1.json) schemas describe older plans.

| Field | Content |
|---|---|
| `file` | the source file as given |
| `semantic_hash` | the hash defined below |
| `ir` | the logical IR |
| `effects` | every effect that a node of the IR has |
| `requested_policy` | the policy of the manifest, with `granted` set to `false` |
| `unknowns` | what cannot be known without the data or a backend |

## The IR

The IR is a list of nodes in execution order. The first node is the scan and the last one is the root. Each operation of the source gives one node.

| `op` | Source |
|---|---|
| `scan` | `from` |
| `filter` | `filter` |
| `derive` | `derive` |
| `spatial_join` | [`spatial_join`](spatial-join.md) |
| `select` | `select` |
| `aggregate` | `summarize` |
| `sort` | `sort` |

Each node lists its output fields with their types and nullability, its effects and its source span. A field has an ID such as `f1` that stays the same in every node. The declared fields come first in the order of the manifest, and the fields that the program defines follow in source order.

The scan has the effect `dataset_read` and every other node has the effect `compute`. The place for the result is an option of the `run` command, so writing is not an effect of the plan.

A `spatial_join` node has the projected point field `position`, the
`predicate`, the result `field` and the ordered `zones_3857` relation.
A join emits zero or one row per zone for each input row. Inline zones
contain sensitive labels and normalized MultiPolygon coordinates, included
in the plan and semantic hash. A file-backed zone relation records the
right dataset name, format and ordered declared schema. These enter the
hash. The file path and contents are excluded. That node has both
`dataset_read` and `compute` effects.

Four forms of the source are resolved before the IR.

- Each argument stands at the place of its parameter, whether it was given by position or by name.
- An integer constant expression is one literal, and so is a negated number.
- Groups are gone. An `and` inside an `and` and an `or` inside an `or` become one list of operands.
- A sort key without a direction has the direction `asc`.

An argument with a `runtime_range` must be checked during the run before the function is called. The coordinates of `point` have one unless they are literals. For `web_mercator`, the argument has a separate `runtime_latitude_range` with inclusive Float64 limits in degrees unless the compiler checked the nested latitude as a constant.

## Unspecified points

The language does not define every result yet. A node lists each open point that can change its result in `unspecified`. A backend must not settle such a point silently.

| Value | Open question | Listed when |
|---|---|---|
| `null_operand` | What does an operator return for a null operand? | The result of an operator can be null. |
| `integer_overflow` | What happens when a result does not fit Int64? | A run computes Int64 arithmetic. |
| `float_non_finite` | What does a division by zero or another result that is not finite give? | A run computes `+`, `-`, `*` or `/` on Float64 values. |
| `nan_comparison` | How does NaN group and sort? | A `by` field or a sort key is Float64. |
| `null_group_key` | Do rows with a null key form a group? | A `by` field can be null. |
| `null_placement` | Do nulls sort first or last? | A sort key can be null. |
| `sort_ties` | How are distinguishable rows with equal sort keys ordered? | The keys cover neither a proven group key nor a [supported complete row](types.md#deterministic-sorting). |
| `order_after_sort` | Do the rows keep the order of an earlier sort? | A `filter`, `derive`, `select` or `spatial_join` follows a `sort`. |

The rows of a program without a `sort` have no order. That is a rule and not an open point.

## The semantic hash

The hash is `sha256:` and the 64 lowercase hexadecimal digits of the SHA-256 of the canonical form. The canonical form is the `ir` value written as follows.

1. Remove the keys `id`, `input`, `root` and `span` from every object. Fields are then known by their names, which are unique in each node.
2. Write the rest as JSON in UTF-8 without whitespace and with the keys of each object in byte order.
3. In a string, escape only `"`, `\` and the characters below U+0020. Use the short escapes `\b`, `\t`, `\n`, `\f` and `\r` where they exist and `\u` with four lowercase hexadecimal digits for the rest.
4. Write each Float64 value (a literal or latitude bound) as `f` and the 16 lowercase hexadecimal digits of its IEEE 754 bits, without quotes. Write every other number as a decimal integer.

The hash therefore covers these points.

- the IR version and the language version
- the name and the format of the dataset
- the names, types, nullability and order of all declared fields, even those that the program does not use
- the operations in order with their expressions, constants, keys and directions
- the output fields, effects, runtime ranges and unspecified points of each node

It does not cover these points.

- whitespace, comments and redundant parentheses
- the other forms listed above that the IR resolves, such as an explicit `asc`
- the path of the source file and the path of the dataset
- the project name, the requested policy and datasets that the program does not read
- the data, the compiler version and the backend

Equal hashes mean that two programs have the same meaning under the same manifest schema. Different hashes do not prove that the meaning differs. Renaming a field that is later dropped, swapping the operands of `and` and splitting one filter into two all change the hash. A result must not be reused on the hash alone, because it does not identify the data, the policy or the backend.

## Errors

| Code | Exit | Condition | Span |
|---|---:|---|---|
| GX-PLAN-001 | 6 | The output fields of all nodes together exceed 8,388,608, where each field counts as 64 plus the bytes of its name. | the stage where the limit is passed |

Listing the fields of each node takes space that grows with the number of stages times the number of fields. The limit stops a small program from using all memory.
