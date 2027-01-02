# Locyx — AI-native geospatial programming language

**Project roadmap, architecture, and implementation plan**  
**Revision:** 0.2 (planning draft) · **Date:** 2026-12-31  
**Repository:** `git@github.com:junnythemarksman/locyx.git`

**Project name:** Locyx (formerly GeoX) · **Source extension:** `.geox` · **Installed CLI:** `locyx` (`geox` remains an alias)

**Project license:** Apache-2.0 · **Project stage:** local spatial alpha

> **Mission:** Make it easier for AI agents to write correct, reproducible, efficient spatial programs than to generate ad hoc Python, Spark or SQL. Make the easiest valid program also the safest reasonable program.

> **North star:** Blood is the architectural and developer-experience reference, not a runtime dependency. GeoX should match its agent-first feedback philosophy and outperform general-purpose alternatives on measured geospatial tasks. No superiority or performance claim is established until independently reproducible benchmarks exist.

This is a proposed plan for the owner and future contributors. Historical sections retain the GeoX name used when they were written. A local compiler and worker now exist; M3 is accepted for its documented local profile and later milestones remain open. The examples and goals below include proposals as well as implemented features; use the [README](README.md) and milestone status for the current scope. A release, trademark clearance and performance superiority are not represented as complete.

**Historical spike (Linux x86-64).** The [backend spike](spikes/duckdb-h3/README.md) ran the first-run fixtures offline with DuckDB 1.4.3, Spatial and a resolution-2 h3o function. Canonical CSV, reordered CSV and Parquet produced the same cell counts. The two-cell case matched the independent h3-js reference. The current worker uses its separately documented pinned engine; a clean-machine release gate remains open.

## Contents

1. [Vision and product strategy](#1-vision-and-product-strategy)
2. [Blood as the design reference](#2-blood-as-the-design-reference)
3. [Scope and non-goals](#3-scope-and-non-goals)
4. [Language and semantics](#4-language-and-semantics)
5. [Compiler and runtime](#5-compiler-and-runtime)
6. [Agent-native interface](#6-agent-native-interface)
7. [Verification and incremental feedback](#7-verification-and-incremental-feedback)
8. [Geospatial correctness](#8-geospatial-correctness)
9. [Security, privacy and reproducibility](#9-security-privacy-and-reproducibility)
10. [Technology decisions](#10-technology-decisions)
11. [Repository backbone](#11-repository-backbone)
12. [Milestones and release gates](#12-milestones-and-release-gates)
13. [First 30 days and initial issue backlog](#13-first-30-days-and-initial-issue-backlog)
14. [Quality, benchmarks and agent evaluations](#14-quality-benchmarks-and-agent-evaluations)
15. [Open-source launch and governance](#15-open-source-launch-and-governance)
16. [Commercial strategy](#16-commercial-strategy)
17. [Risks and decision log](#17-risks-and-decision-log)
18. [Definition of done and next action](#18-definition-of-done-and-next-action)
19. [References](#19-references)

---

## 1. Vision and product strategy

### 1.1 The problem

An agent solving a spatial task today has to choose among libraries, query dialects, execution engines, coordinate conventions, spatial indexing algorithms, data formats and visualization tooling. A plausible SQL statement or Python script can run without error while returning geographically wrong results.

Examples of failure:

- Buffering a longitude/latitude geometry by 500 assuming meters.
- Swapping latitude and longitude when indexing H3 or importing data.
- Treating a missing CRS as WGS84 when the source format makes no such guarantee.
- Counting raw GPS events as unique visitors.
- Using H3 cell approximations as exact spatial containment.
- Generating expensive cross joins and collecting distributed data to the driver.
- Leaking a location dataset to an external model during debugging.
- Waiting on large data jobs to discover a simple schema error.

GeoX should make these errors visible before expensive execution where possible, and make unresolved uncertainty explicit. Optimize the total **prompt → correct verified result** time, not merely the number of characters in the source.

### 1.2 Who it is for

| User | First high-value job | Why GeoX |
|---|---|---|
| AI agents | Generate, check and repair spatial scripts | Small grammar, canonical types, rich diagnostics |
| Mobility engineers | GPS → H3, hourly density, trajectory QA | Unit-, time- and resolution-aware operations |
| GIS analysts | Spatial joins, buffers, area and proximity | Geographic semantics rather than engine quirks |
| Data engineers | Reproducible vector ETL | Declarative plans, schema checks, portable outputs |
| Geospatial platform teams | Expose safe spatial tools to agents | Capability manifests, controlled execution |
| Researchers | Share repeatable spatial experiments | Fixtures, version locks and provenance |

Start with mobility and spatial ETL, leveraging the owner's H3, Apache Spark/Dataset<Row>, GPS and mapping experience. Early users need an executable, narrow workflow more than a wide but incomplete language.

### 1.3 Product positioning

**GeoX is a declarative spatial language with a verification-oriented compiler and execution runtime, not another chatbot, GIS application or database.** It should plug into systems people already use.

- GeoX code and constraints remain inspectable, versionable and reviewable.
- Existing engines perform actual computation.
- LLMs are optional clients; the compiler works without them.
- Open source remains fully functional for local use.
- Avoid making spatial truth depend on a model's output.
- Human usability still matters: terse, composable, regular syntax; short explanations; no deliberately cryptic token minimization.

### 1.4 Working name and identity

Continue using GeoX internally. The name is not cleared: an existing independent geospatial development identity uses GeoX at https://geox.dev/ [R12]. Check applicable trademarks, GitHub organizations/repositories, package registries, domain names and executable conflicts before launch. The owner-provided repository path is not evidence that any registry namespace or trademark is available. Consider publishing under the Geonix umbrella or a distinctive qualified name if conflicts remain; preserve a migration plan for the CLI and file extension.

## 2. Blood as the design reference

Blood's public repository describes incremental checks, affected-test execution, explicit services/effects, property-based tests, finite-state model checking, compiler-integrated tooling and shipped documentation. It is general-purpose and early pre-alpha; do not inherit its maturity claims or reproduce its syntax simply because it is the inspiration [R1–R4].

### 2.1 Translate Blood's strengths into GeoX

| Blood philosophy | GeoX equivalent | Priority |
|---|---|---|
| Fast compile/check cycle | Parse/bind/type-check without database startup; warm incremental check | P0 |
| Reuse unchanged verification work | Dependency graph of declarations, datasets, plan nodes, rules and tests | P0 design; P1 cache |
| Refinement / constrained values | Coordinates, distance, CRS, units, H3 resolutions, nullability | P0 |
| Explicit effects and failure channels | Read/write/network/compute capabilities; typed errors; fixture providers | P0 |
| Built-in testing | Unit, property, differential and spatial conformance tests | P0 |
| Models with counterexamples | Finite plan/state invariants; minimal failing rows; explicit proof scope | P1/P2 |
| Local version-matched agent skill | Bundled SKILL.md, machine-readable signatures, targeted help | P0 |
| Discover existing reusable functions | Search/show/signature/capabilities commands | P0 |
| Compact check/test output | Stable JSON errors and summaries, no raw backend log floods | P0 |
| Re-run only reachable tests | Dependency-aware test invalidation plus full release verification | P1 |
| Package/toolchain management | Pinned compiler/engine/extensions, migration notes | P0 lock; P2 packages |
| Structured task execution | Cancellation, timeout, resource limits, safe publication | P1 |

Do **not** build a self-hosting general-purpose compiler, custom memory allocator, native machine-code backend, general-purpose type theory, package ecosystem or a bespoke geometry kernel just to imitate Blood. GeoX's domain-specific advantage is semantic precision and validated execution on existing engines.

### 2.2 Where GeoX should go beyond the reference for spatial agents

1. **Geographic semantics:** statically typed CRS, units, geometry types, time and indexing resolution.
2. **Data-aware feedback:** schema-only checks before scans; small synthetic or approved bounded fixtures before expensive jobs.
3. **Cost-aware plans:** distinguish estimated vs unknown I/O, row expansion, joins, memory and spend; do not hide uncertainty.
4. **Production-safe effects:** permissions attached to the plan; read-only preview, staged writes, explicit approval for risky publication.
5. **Evidence-aware outputs:** lineage, input hashes, quality counters, backend versions, semantic accuracy/approximation flags.
6. **Self-discovery:** agents query a version-matched vocabulary and capabilities rather than guess APIs from their pretrained memory.
7. **Continuous agent evaluation:** benchmark repair loops, silent wrong answers, action safety, tokens and end-to-end correctness, not just compilation speed.

### 2.3 Operating rules for agents (ship with GeoX)

- Read the installed skill and version first; do not rely on memorized GeoX syntax.
- Inspect the input schema and CRS metadata through permitted, redacted interfaces.
- Use built-in functions before inventing new ones.
- Prefer one canonical representation for each operation.
- Run check → plan → fixture test → authorized preview → run; recheck after edits.
- Stop when CRS, time semantics, source permissions or user intent is ambiguous.
- Do not fix errors by silently weakening contracts, changing units, dropping data or disabling policy.
- Only apply automatic changes marked semantics-preserving and tied to the exact source digest.
- Stop after repeated diagnostic fingerprints or exhausted time/repair budget; ask a human.
- Surface limitations and uncertainty; never claim tests prove correctness for every possible input.

## 3. Scope and non-goals

### 3.1 First release (v0.1: working, local, experimental)

One **vertical slice**: typed CSV/Parquet GPS events → validated points → H3 cell counts → deterministic output. It must include a parser, binder and type checker, typed IR, DuckDB execution, diagnostics, plan introspection, fixtures, documentation and policy enforcement. Extend only after this works end to end.

| Feature | v0.1 | v0.2–0.3 | Later |
|---|---|---|---|
| Local CSV/Parquet, typed bindings | Yes | More formats | Connectors |
| Basic scalar/row expressions | Yes | Broader functions | User functions if justified |
| Point + H3 indexing | Yes | H3 parent/boundary and cell area | S2/other indexes |
| Filter, derive, select, group, sort | Yes | Windows and joins | Streaming |
| JSON/CSV/Parquet output as supported | Yes | GeoParquet and GeoJSON | Tiles |
| CRS-aware geometry operations | Point only | Projected 2D geometry, transform, spatial join | Wider geometry and geodesics |
| Validation and quality report | Yes | Contracts and quarantine | Advanced quality rules |
| Check, plan, test, run | Yes | Incremental and explain expansion | Long-lived LSP/daemon |
| Agent skill, docs/search | Yes | MCP, eval expansion | Registry |
| DuckDB | Yes | More optimization | PostGIS/Spark adapters |
| Spark/Sedona | No | Spike after verified demand | Distributed beta |
| Raster, routing, ML, 3D maps | No | No | Separate RFCs |

### 3.2 Explicit non-goals

- Not a replacement for QGIS, ArcGIS, GDAL, PostGIS, Earth Engine, DuckDB or Spark.
- Not arbitrary shell/Python/SQL execution disguised as GeoX expressions.
- Not a language requiring an LLM API key for normal operation.
- Not a full general-purpose language; no arbitrary recursion, dynamic evaluation, uncontrolled code generation, or production multi-tenancy in v0.1.
- No personal-level mobility tracking workflows or raw location telemetry in the public demo.
- No distributed backend, graphical editor, custom storage engine or cloud dependency until the local correctness and usability gates pass.

### 3.3 Which workflows to pursue after the local release

**First candidate: open a field survey offline.** A small GIS team should be able to take a field crew’s GeoPackage, select the inspections layer by name and run a district assignment without first exporting to CSV. Start with read-only 2D vector layers. This builds on the M3 point-in-polygon join and gives partners a result they can cross-check in their desktop GIS. OGC identifies mobile use with limited connectivity as a GeoPackage use case. [OGC GeoPackage](https://www.geopackage.org/)

**Second candidate: explain a changed map.** A maintainer refreshing a monthly layer needs to know which features appeared, disappeared, moved or changed attributes. For a moved feature, report both its old and new H3 cells so the maintainer can identify the affected aggregates. Distinguish a missing source record from a confirmed closure. Start with local snapshots and publisher-stable identifiers. Overture publishes a changelog for this workflow. [Overture Data Changelog](https://docs.overturemaps.org/gers/changelog/)

**Selection experiment.** During the interviews in §16.1, ask analysts to walk through their last refresh or field handoff before showing either proposal. Record manual conversions, time to a checked result, failure examples and their existing comparison tool. Ask willing teams for a shareable fixture or synthetic equivalent with expected results. Pilot one workflow once two teams can supply examples. Promote it when both teams repeat it on a second dataset, reproduce the expected results and can identify a manual step they retired. Document a decision to defer if the existing tool already solves the task adequately.

## 4. Language and semantics

All examples in this section describe the **proposed** v0.1 contract and should become executable fixtures. There is one canonical pipeline syntax using `|>`, explicit named arguments for spatial operations, and no undocumented alternatives.

### 4.1 First GeoX program

```geox
from pings
|> filter is_present(lon) and is_present(lat)
|> derive position = point(lon: lon, lat: lat)
|> derive cell = h3(position, resolution: 2)
|> summarize events = count() by cell
|> sort cell
```

Rather than embed arbitrary paths or credentials in code, bind `pings` to a declared dataset in a project manifest. The CLI selects authorized output.

Illustrative project manifest (`geox.toml`):

```toml
[project]
name = "mobility-example"
language = "0.1"

[datasets.pings]
path = "fixtures/pings.csv"
format = "csv"

[datasets.pings.schema]
lon = "Float64?"
lat = "Float64?"

[policy]
read_roots = ["fixtures"]
write_roots = ["out"]
network = false
max_input_bytes = 10485760
max_output_rows = 10000
timeout_ms = 10000
```

Actual policy comes from trusted CLI/operator configuration intersected with a project policy, not from a generated manifest alone. The agent cannot grant itself more authority by editing the manifest. Limits are examples and need OS/runtime enforcement.

CSV fixture (`fixtures/pings.csv`):

```csv
lon,lat
40,45
40,45
,45
```

Expected result when serialized as JSON (two raw input events, not unique people):

```json
[{"cell":"822d57fffffffff","events":2}]
```

The H3 reference documents latitude 45°, longitude 40° at resolution 2 mapping to this cell [R5]. Confirm against a pinned H3 implementation in CI. Both input values are plausible latitudes, so this fixture also detects axis swaps; test additional distinct coordinates.

### 4.2 Minimal grammar

Normative grammar should live in `spec/grammar.ebnf`. A sketch to refine in RFC-001:

```ebnf
program      = "from", identifier, { "|>", operation }, EOF ;
operation    = filter | derive | select | summarize | sort ;
filter       = "filter", expression ;
derive       = "derive", identifier, "=", expression ;
select       = "select", identifier, { ",", identifier } ;
summarize    = "summarize", assignment, { ",", assignment },
               "by", identifier, { ",", identifier } ;
assignment   = identifier, "=", expression ;
sort         = "sort", identifier, [ "asc" | "desc" ],
               { ",", identifier, [ "asc" | "desc" ] } ;
expression   = or_expr ;
or_expr      = and_expr, { "or", and_expr } ;
and_expr     = not_expr, { "and", not_expr } ;
not_expr     = [ "not" ], compare_expr ;
compare_expr = additive, [ compare_op, additive ] ;
additive     = multiply, { ("+" | "-"), multiply } ;
multiply     = unary, { ("*" | "/"), unary } ;
unary        = [ "-" ], primary ;
primary      = literal | identifier | call | "(", expression, ")" ;
call         = identifier, "(", [ argument, { ",", argument } ], ")" ;
argument     = [ identifier, ":" ], expression ;
compare_op   = "==" | "!=" | "<" | "<=" | ">" | ">=" ;
```

As in SQL, `not` binds more loosely than comparison, so `not a == b` means `not (a == b)`.

Grammar implementation must define identifier/keyword rules, comments, escapes, numeric range, unit suffixes (phase-dependent), EOF handling, positional-before-named argument order, duplicate arguments and error recovery. Prefer a small handwritten lexer plus Pratt parser or a well-tested Rust parser crate. Decide after a two-day prototype. Define whitespace and line endings; use canonical formatting.

### 4.3 Type system

Use static typing, schema-bound field references, and nullable values. Dynamic data validation complements static checking: a column declared Float64 is not proof that every coordinate is geographically valid.

| Logical type | Meaning and constraint |
|---|---|
| Bool, Int64, Float64, String | Explicit scalar types; reject implicit lossy conversions |
| T? | Nullable T; null does not mean empty or zero |
| Longitude, Latitude | Finite values in GeoX's documented ranges, validated at runtime when data-dependent |
| Point<CRS> | Typed point with known coordinate system and axis convention |
| Geometry<Kind, CRS> | Later: typed 2D geometry; no implicit CRS mixing |
| Distance<Unit>, Area<Unit> | Later: dimensionally typed quantities; explicit conversion |
| H3Cell<R> | H3 cell at compile-time-known resolution R in 0..15 |
| Timestamp<UTC> | Later: explicit UTC timeline; local times require timezone/DST handling |
| Row<Schema>, Table<Schema> | Named fields with types and nullability |

Use a closed builtin function registry with stable operator IDs and typed signatures. A literal such as resolution 16 fails statically. A coordinate value read from a file is runtime-validated and counted. For v0.1, point construction accepts numeric, non-null longitude and latitude, verifies finite ranges, and returns `Point<OGC:CRS84>`. Filter-based non-null refinement is allowed only for recognized predicates such as `is_present(field)` with documented semantics; otherwise require an explicit validator. Reject invalid coordinates by default rather than silently filtering them.

- No implicit meter↔degree conversion.
- Null propagation and SQL three-valued logic must be formalized. A filter keeps only true; false and null do not pass.
- Distinguish `count()` (rows), `count(field)` (non-null values) and future `count_distinct(field)`; never silently exchange meanings.
- Output records are a multiset unless explicitly sorted. Define null sort placement and tie-break behavior; tests compare multisets unless order is requested.
- Define field name collisions; require explicit alias/overwrite syntax in later releases.
- Group keys and aggregate values define the resulting schema; ungrouped fields are not implicitly carried.
- Fail on unsupported operations or nonrepresentable types. No hidden fallbacks or unsafe casts.

### 4.4 Standard library strategy

Keep a single source of truth, ideally a declarative registry compiled into type-checking, documentation and agent prompts.

For each builtin record: operator ID, version, signature, type rules, null behavior, semantics, errors, effects, backend support, SQL lowering, documentation, examples, tests, and expected complexity class when meaningful.

| Family | Initial operators | Extension roadmap |
|---|---|---|
| Core | comparison, arithmetic, is_present, count | cast, sum, mean, distinct, join, window |
| Coordinates | point | CRS assertion, transform, distance |
| H3 | h3 | parent, children, center, boundary, area, polygon cover |
| Geometry | point | within, covers, intersects, buffer, area |
| Time | none in first slice | UTC timestamp, duration, calendar bucketing |
| Quality | validity in point, schema checks | assert, report, quarantine |
| Output | result encoding via CLI | GeoParquet, GeoJSON, tiles |
| Mobility | event count | sessionization, trips, dwell, OD flows, map matching |

Mobility-specific semantics must be explicit about observation intervals, privacy thresholds and definitions. Raw event counts are not counts of visits, devices, trips or people.

## 5. Compiler and runtime

### 5.1 Architecture diagram

```mermaid
flowchart TD
    U["AI agent or human"] --> C["GeoX CLI / SDK"]
    S[".geox + versioned dataset manifests"] --> P["Lexer and parser"]
    C --> P
    P --> A["AST with source spans"]
    A --> B["Binder and schema resolver"]
    B --> T["Type and semantic checker"]
    T --> I["Typed immutable logical IR"]
    I --> V["Capability, policy and plan validation"]
    V --> O["Conservative optimizer"]
    O --> L["Backend lowering"]
    L --> D["DuckDB adapter (v0.1)"]
    L -. future .-> SP["Spark / Sedona adapter"]
    D --> W["Isolated worker"]
    SP -. future .-> W
    W --> R["Results + validation + run manifest"]
    T --> F["Structured diagnostics"]
    V --> F
    W --> F
    F --> C
```

### 5.2 Separation of concerns

1. **Syntax:** tokenize and parse text, preserve spans, produce structured parse errors, recover safely.
2. **Binding:** resolve dataset and field IDs against authorized schemas; names become internal IDs rather than SQL fragments.
3. **Semantic analysis:** check types, nullability, CRS, H3 resolution, unit dimensions, effect requirements and function contracts. No backend calls.
4. **Logical IR:** immutable typed tree/DAG. Start with Scan, Filter, Project/Derive, Aggregate, Sort. Add joins only with defined semantics.
5. **Policy:** statically inspect and authorize plan, dataset, output and required capabilities; a plan does not approve itself.
6. **Optimization:** safe projection/filter pruning and elimination of no-op expressions. Prove equivalence or use tests before introducing rewrites. Validation order matters.
7. **Lowering:** generate safe backend AST/SQL with bind parameters and internal identifiers. No raw user-provided SQL.
8. **Runtime:** stage/read data, manage limits/cancellation, evaluate checks, execute, stage output, validate and publish atomically.
9. **Reporting:** emit canonical plan, diagnostics, row reconciliation and reproducible run metadata. Avoid raw sensitive rows.

### 5.3 Typed IR contract

Use an internal Rust enum and a versioned JSON representation for inspection/interop. Example *abbreviated* IR (not the full schema, no source spans shown):

```json
{
  "ir_version": 1,
  "root": "n5",
  "nodes": [
    {"id":"n1","op":"scan","dataset":"pings"},
    {"id":"n2","op":"filter","input":"n1","predicate":{
      "op":"and","args":[
        {"op":"is_present","field":"lon"},
        {"op":"is_present","field":"lat"}
      ]}},
    {"id":"n3","op":"derive","input":"n2","field":"position",
      "expr":{"op":"point","lon":"lon","lat":"lat"},
      "type":"Point<OGC:CRS84>"},
    {"id":"n4","op":"derive","input":"n3","field":"cell",
      "expr":{"op":"h3","point":"position","resolution":2},
      "type":"H3Cell<2>"},
    {"id":"n5a","op":"aggregate","input":"n4","keys":["cell"],
      "aggregates":[{"as":"events","op":"count_rows"}]},
    {"id":"n5","op":"sort","input":"n5a","keys":[{"field":"cell","direction":"asc"}]}
  ]
}
```

The actual schema includes per-node output fields, nullability, stable field references, source maps, constraints, effect summary, semantic versions, approximate/exact status and required backend capabilities.

- Canonicalize and hash semantic IR excluding source spans, absolute paths and transient IDs. Formatting-only edits must not change semantic identity.
- Record dataset content or verified version fingerprints, backend and extension lock, policy and relevant settings separately in a run identity.
- Never reuse results when data, permissions, backend semantics or relevant configuration changed.
- Reject unsupported IR versions. Do not execute externally supplied IR before full validation and effect checks.

### 5.4 DuckDB execution

Use local embedded DuckDB, pinned spatial extension and a verified H3 implementation. The official Spatial extension requires explicit loading [R6]. Compare the H3 community extension against the official H3 binding and decide which path is reliable on target machines [R7]. A capability probe must run before data scans, and missing features yield a diagnostic, not an automatic web install.

Lower to equivalent expressions and SQL, pass values as parameters, and map logical IDs to generated safe identifiers. Estimate cost using authorized metadata—do not perform unbounded sampling in check/plan. Handle invalid rows with guarded evaluation or materialized validated staging, because an optimizer may move casts or expressions before a filter. Validate output and reconcile counts. For runtime timeouts, enforce a process deadline and stop the worker; a query timeout alone is not a full security boundary.

### 5.5 Multi-backend roadmap

Keep logical semantics independent of physical execution. Introduce a `Backend` interface: probe, supported capability set, lower, execute, cancel and metadata reporting. Start with exactly one backend and no automatic engine selection.

Only after local usability evidence:
- Spark/Sedona adapter for large-scale vector workloads [R10]; use Spark DataFrame API and compatible Sedona functions with version locks.
- PostGIS adapter for in-database execution where data gravity matters.
- Arrow/Parquet boundaries for portable typed data; avoid unnecessary materialization.
- Per-operator conformance tests across engines. The same program must produce equivalent semantics, or the backend rejects it.
- Spark: skew/partitioning metrics, broadcast decision visibility, shuffle limits, no silent driver collection, no automatic fallback to a semantically different computation.
- Preserve engine-specific capability metadata; physical plans and run costs can differ while the logical result stays equivalent.

## 6. Agent-native interface

### 6.1 CLI contract (proposed)

| Command | Behavior |
|---|---|
| `geox --version` | Compiler, language, IR and protocol versions |
| `geox init` | Scaffold a minimal local project; no implicit network access |
| `geox doctor --json` | Inspect installed engines and capabilities; no remote probing by default |
| `geox docs search "h3" --json` | Search bundled, version-matched registry |
| `geox docs show h3 --json` | Return function signature, constraints, examples and effects |
| `geox schema pings --json` | Authorized schema metadata; no row contents by default |
| `geox fmt examples/h3.geox` | Canonical formatting; `--check` must not write |
| `geox check examples/h3.geox --json` | Parse and semantic checks; no query execution |
| `geox lint examples/h3.geox --json` | Static advice; clearly separate warnings from errors |
| `geox plan examples/h3.geox --json` | Logical plan, effects, estimates and unknowns |
| `geox test --json` | Run fixture and invariant tests with explicit budgets |
| `geox preview examples/h3.geox --limit 100 --json` | Bounded, policy-approved execution; partial result clearly labeled |
| `geox run examples/h3.geox --output out/result.json --json` | Execute authorized plan; emit run report, stage output |
| `geox explain examples/h3.geox --json` | Explain types, data lineage, plan and validation |
| `geox agent skill` | Print the bundled v0.1 skill and its local path |
| `geox mcp` | Read-only-by-default structured agent integration; later |

Add one-file, project and test selection options only when supported. Each JSON mode produces one documented object on stdout; progress goes to stderr (redacted). Version the JSON schema and output guarantees. Avoid requiring agents to scrape ANSI logs or Markdown.

Define stable codes: 0 success; 2 syntax/type/spec error; 3 discovery or unsupported capability; 4 policy denied; 5 runtime/data failure; 6 limit/cancellation; 7 tests failed. Reserve 1 internal/unexpected error (no hidden success). Document exact semantics and test exit codes.

### 6.2 Machine-readable diagnostics

Example for invalid H3 resolution (illustrative span):

```json
{
  "schema_version": 1,
  "ok": false,
  "diagnostics": [{
    "code": "GX-TYPE-001",
    "severity": "error",
    "phase": "typecheck",
    "message": "H3 resolution is outside the supported range.",
    "span": {"file":"examples/h3.geox","start":95,"end":97},
    "expected": {"type":"integer","min":0,"max":15},
    "actual": {"value":16},
    "hint": "Choose a resolution from 0 to 15 according to the required spatial granularity.",
    "fixes": []
  }]
}
```

Use half-open UTF-8 byte spans internally, with a separate line/column position adapter for editors. Stable diagnostic IDs and machine fields (not message substrings) drive repair. Include docs lookup identifiers and related spans. Do not auto-clamp resolution, guess CRS, choose a buffer projection or suppress failures. Auto-fixes should carry a source digest and a semantics-preserving classification.

### 6.3 Bundled skill and agent onboarding

Ship version-matched `skills/geox/SKILL.md` in source and release artifacts plus concise reference index. Provide discoverable command signatures, examples, known limitations and migration notes. Keep the repo's `AGENTS.md` short and point to canonical invariants rather than duplicate the spec. The install-time documentation must work offline.

Suggested user prompt for a future release:

> Use GeoX for this spatial task. Verify the installed toolchain and read its bundled skill. Inspect only authorized schema metadata, choose the smallest supported workflow, run check and plan, explain ambiguity, test using synthetic fixtures, and request permission before restricted data access or publishing results. Report the output and run manifest.

### 6.4 MCP and integration (after CLI contract is stable)

MCP tools should be thin wrappers around the same compiler APIs, not an independent interpreter:

- `geox_capabilities`, `geox_search_docs`, `geox_get_signature`, `geox_check`, `geox_plan`, `geox_test_fixture`.
- Optional `geox_preview` and `geox_run` require explicit trusted grants, bounded inputs, authorized dataset IDs and output destinations.
- Treat source data, docs from dependencies, metadata and errors as untrusted input, never instructions.
- Do not expose raw SQL, shell commands, credentials or arbitrary paths as generic tools.
- Return schema-versioned results, structured errors, artifacts and provenance.
- Later: LSP diagnostics/hover/completion, Python SDK, Java client for Spark, VS Code extension. Maintain one semantics implementation; editors and SDKs reuse the CLI/core.

## 7. Verification and incremental feedback

### 7.1 Contracts and effects

Compiler tracks required effects of each plan: dataset read, local artifact write, compute, external network (disabled in v0.1). The manifest requests capabilities, but only the operator can grant them. No hidden effect by a builtin. Declared effect/provider interfaces let test fixtures stand in for actual datasets; no credentials in source.

Separate verification levels:
1. **Static:** valid syntax, types, CRS compatibility, function availability, permissions requested.
2. **Data preflight:** declared schemas, supported metadata, file identity; authorize reads before inspection.
3. **Runtime contracts:** coordinate bounds, invalid geometry, null/missing policy, cardinality and quality rules.
4. **Postconditions:** row counts, distinct groups, output schema, geometry validity as applicable.
5. **Property tests:** generated coordinates, boundary conditions and invariants with shrunk counterexamples.
6. **Finite model verification (later):** plan state machine, permission transitions, safe publication and selected bounded invariants. Report model assumptions and finite scope. Never represent model/test success as proof of all real-world spatial correctness.

Test syntax and assertion DSL can evolve via RFC; first fixtures can use expected JSON files plus a manifest. Avoid expanding the language before the core works.

### 7.2 Dependency-aware incremental architecture

Track dependencies between syntax declarations, schema fingerprints, function semantics, typed plans, manifests, backend locks and fixtures.

- Start with deterministic whole-file check; cache parsed/typed results on content plus schema/version hashes.
- Move to declaration/node granularity only when measurements justify it.
- Invalidate downstream types on schema/contract change, tests on reached definitions and data/runtime pins, and capabilities on policy change.
- Separate syntax cache, check cache, test cache and optional execution cache.
- Do not reuse physical execution results unless data fingerprints and access rights are verified. Local metadata alone (mtime/size) is not a cryptographic content identity.
- Use lock-safe atomic cache writes, versioned cache schema, eviction and `--no-cache`.
- Provide an explainable invalidation report. A full clean build/test must agree with incremental mode.
- Run complete suites in release CI; affected tests are for rapid inner loops, not a release waiver.
- Long-lived daemon/LSP only after a measured process-startup bottleneck.

### 7.3 Performance goals (targets, not claims)

On a documented reference machine and pinned fixture: warm check small script <100 ms p95, cold check <500 ms p95, warm recheck after local edit <100 ms p95, small fixture test <2 s p95 (exclude one-time installation and report it separately). Release targets may be ratcheted after baseline capture. Prioritize correctness if speed trade-offs arise. Model benchmarks should measure total time to verified completion, not compiler time alone.

## 8. Geospatial correctness

### 8.1 Coordinate reference systems

- Canonical geographic point constructor uses explicit longitude and latitude, x=lon/y=lat, OGC:CRS84. Geographic coordinates are degrees; units cannot be inferred from arbitrary WKT.
- EPSG:4326 official axis order and common interchange convention can differ. Preserve declared CRS and axis metadata; convert deliberately at source/backend boundaries. DuckDB documents changing axis conventions; pin tested versions and configure/test axis behavior explicitly [R6, R8].
- GeoParquet 1.1: absent CRS key defaults to OGC:CRS84; explicit null means unknown. Plain WKB does not inherit that default [R9].
- Do not guess CRS on unknown metadata. Require a trusted declaration and explain that `set_crs` is metadata assertion whereas `transform` changes coordinates.
- Require compatible CRS, dimension and edge model for geometry operations. Reject unsupported epochs, 3D, spherical edges or antimeridian behavior rather than silently flatten.
- Planar vs geodesic distance and area must be distinct operations or explicit mode with well-defined units. Do not perform meter buffers in degrees; do not pick a projected CRS automatically when projection choice materially changes results.

### 8.2 H3

- Validate resolution integer 0–15.
- Use official H3 semantics and named longitude/latitude arguments. Internally use H3's expected argument order; verify reference fixtures.
- H3Cell<R> resolution is part of its type. Serialize as canonical lowercase hex strings at interchange boundaries (avoid signed integer loss, floating-point JSON precision).
- H3 includes pentagons and irregular cases; test rather than assume every cell has six neighbors.
- Distinguish logical parent/child containment from geometric containment; a parent's polygon is not exactly the union of children's boundaries [R5].
- Polygon center-based fill is approximate with respect to overlap, and is not a valid universal exact-join filter. Use a proven conservative candidate superset and exact spatial predicate refinement; document approximation if selected.
- For density normalize by cell-specific area when required; do not label count as density.
- Test H3 boundary coordinate order when exporting polygon rings.

### 8.3 Spatial relationships (v0.2)

Define exact boundary semantics: strict interior tests differ from boundary-inclusive covers. Point-on-boundary, holes, overlapping polygons, multipart geometry, null, empty and invalid geometry need hand-labeled fixtures. Return all applicable matches unless user explicitly sets a deterministic tie-breaker. Record unmatched rows and joins that expand row counts; do not arbitrarily deduplicate.

Conformance cases: point in polygon interior, edge, vertex, hole and outside; disjoint/multi polygons; same point across mixed CRS; transposed axes; near poles, negative coordinates and antimeridian. Unsupported cases must fail with a clear diagnostic rather than silently return wrong results. Floating-point comparisons use documented tolerances and topology equivalence, not byte equality for geometry.

### 8.4 Mobility and time

Add UTC timestamps only with explicit parser and missing-zone policy. Define half-open time buckets, DST policy for local calendar intervals, deduplication keys and ordering for equal timestamps. GPS accuracy is not guaranteed by a syntactically valid point. For trajectory/dwell/sessionization, require documented gap thresholds, speed units, sampling limitations and deterministic order. Add synthetic trajectories and edge-case time fixtures before releasing each algorithm.

## 9. Security, privacy and reproducibility

Treat AI-generated programs as untrusted. Threat model includes malicious/lossy generated code, path traversal and symlinks, malicious file payloads and exploit chains, SQL injection, resource exhaustion, data/credential leakage, unauthorized writes, untrusted extensions and prompt injection via data.

### 9.1 Safety controls

- Read-only by default; trusted operator grants dataset roots/IDs and output destinations. Canonicalize/verify paths, reject traversal, unapproved symlinks and out-of-root access. Re-check at worker open.
- No network, arbitrary file paths, dynamic SQL, shell execution, arbitrary plugins or extension installation at run time in v0.1.
- Lower only validated IR; quote/map identifiers and bind literal values, never concatenate user input into SQL statements or identifiers.
- Pin/provision extensions explicitly at bootstrap; offline normal operation. Never accept public downloads merely because a script requests them.
- Engine flags alone are not isolation. DuckDB's security guidance treats SQL and data as trusted [R11]; isolate untrusted execution in a process/OS boundary with restricted filesystem, network, CPU, memory, output and deadline. Investigate platform-specific constraints; if isolation is not available, do not claim hostile multi-user safety. Trusted local development remains separate.
- Stage authorized input/output explicitly; confirm selected engine configuration permits intended staged reads while blocking everything else.
- Kill timed-out workers, clean scratch on failure, validate results and atomically publish output only after success. No partial result masquerading as final.
- Limit data scans, output rows/bytes, join expansion, concurrency, threads, memory/spill, time, and optional monetary spending. Unknown expensive plans require human confirmation; a row limit applied at output is not a scan budget.
- No raw data or secrets in errors, traces, agent tool results, CI or default telemetry. Telemetry off by default; any opt-in must be documented.
- Provide dry-run capability display and record decisions without exposing data. No automatic elevation.

### 9.2 Location-data privacy

Use synthetic fixtures and appropriately licensed aggregate datasets in public. Precise mobility histories can reveal sensitive patterns even with pseudonymous IDs. Minimize schemas, restrict individual data, set retention rules, apply explicit aggregate/threshold policies, and avoid promising anonymity from simple hashing or H3 grouping. Deployment owners must review applicable location-data and privacy requirements before processing real datasets. Never commit raw company/customer data.

### 9.3 Reproducible runs

Generate a versioned run manifest containing: program and semantic IR digest, source IDs and permitted input fingerprints, schema/CRS metadata (redacted as needed), compiler/engine/extension versions, operation/capability settings, data-quality counters, plans, result hashes, policy outcome, time and resource metrics. Separate semantic identity from run occurrence timestamps. Capture seeds; avoid implicit clock and random sources. Document floating-point/non-deterministic engine limitations; compare semantically where byte equality is impossible.

## 10. Technology decisions

### 10.1 Recommended implementation stack

| Component | Recommendation | Why / trade-off |
|---|---|---|
| Implementation language | Rust | Type safety, native CLI distribution, explicit IR; FFI and packaging take work |
| CLI | clap or equivalent | Stable typed command schema |
| Serialization | serde/serde_json; TOML parser | Machine-readable IR, configs and diagnostics |
| Parsing | Handwritten lexer + Pratt parser or a small mature library | Precise errors and controllable small grammar; spike first |
| Runtime | DuckDB native/embedded binding | Fast local columnar SQL; pin tested engine + ABI |
| Spatial | DuckDB Spatial (later PROJ/GEOS as needed) | Reuse well-tested primitives; don't rewrite geometry |
| H3 | Official H3 implementation/binding or tested DuckDB extension | Reference parity, packaging availability; test both |
| Interchange | CSV, Parquet, JSON; then Arrow/GeoParquet 1.1 | Portable data/geometry metadata |
| Testing | Rust unit/integration, property tests (e.g. proptest), fuzzing and fixtures | Shrinking, regression detection |
| CI | GitHub Actions | Linux/macOS initially; Windows as verified |
| Docs | Markdown + versioned generated reference | Bundled offline docs and searchable agent skill |
| Distribution | Signed/checksummed binaries and source build | Avoid mandatory cloud/service dependencies |

Do not bind to unverified latest versions. Lock dependencies, test native builds on supported platforms and record licenses. Use a capability spike to choose H3 strategy and DuckDB binding. Rust is a recommendation, not a confirmed existing repository decision. Python is viable for a spike but avoid maintaining two competing compilers. If the owner chooses Rust, use minimal crates initially; avoid premature multi-crate architecture.

### 10.2 Portability

First target Linux x86-64 and macOS arm64 (owner has macOS/M4 experience). Test Windows x86-64 in CI as a best-effort target, promote only if native extensions are reproducible. Prefer `cargo build --locked` with documented toolchain. Publish OS and CPU requirements and known unsupported configurations. Confirm every engine/extension binary and redistribution license before including it in releases.

## 11. Repository backbone

Suggested repository layout; add actual components only as they are implemented. Avoid empty crates and placeholder features that imply support.

```text
GeoX/
├── README.md
├── ROADMAP.md
├── AGENTS.md
├── LICENSE
├── NOTICE                      # if applicable
├── THIRD_PARTY_NOTICES.md
├── CONTRIBUTING.md
├── CODE_OF_CONDUCT.md
├── SECURITY.md
├── CHANGELOG.md
├── Cargo.toml
├── Cargo.lock
├── rust-toolchain.toml
├── .gitignore
├── .github/
│   ├── workflows/ci.yml
│   ├── workflows/release.yml
│   ├── ISSUE_TEMPLATE/
│   └── pull_request_template.md
├── spec/
│   ├── grammar.ebnf
│   ├── semantics.md
│   ├── types.md
│   ├── effects.md
│   └── schemas/
│       ├── diagnostics-v1.json
│       ├── ir-v1.json
│       └── run-manifest-v1.json
├── src/
│   ├── main.rs
│   ├── lib.rs
│   ├── cli/
│   ├── syntax/
│   ├── bind/
│   ├── types/
│   ├── ir/
│   ├── registry/
│   ├── diagnostics/
│   ├── policy/
│   ├── backends/duckdb/
│   ├── runtime/
│   └── cache/
├── examples/
│   └── mobility-h3/
│       ├── geox.toml
│       ├── h3.geox
│       ├── fixtures/pings.csv
│       └── expected/result.json
├── tests/
│   ├── fixtures/
│   ├── golden/
│   ├── conformance/
│   ├── negative/
│   └── integration/
├── benchmarks/
├── evals/agents/
├── skills/geox/SKILL.md
└── docs/
    ├── architecture.md
    ├── invariants.md
    ├── quickstart.md
    ├── security-model.md
    ├── compatibility.md
    ├── reference/
    ├── adr/
    └── rfc/
```

### 11.1 Git bootstrap with the owner's remote

**Important:** the remote already exists and may contain code, commits or a README. Inspect it locally first. Do not initialize over it, force-push, or publish private data.

```bash
# In a directory where you want your local checkout:
git clone git@github.com:junnythemarksman/GeoX.git
cd GeoX
git remote -v
git status
git log -5 --oneline  # may be empty on a new repo
git branch -a
```

If you already have a checkout, use that instead. If the clone is empty, create the initial branch (normally main) in accordance with the repo default. Otherwise create a feature branch from the existing default branch:

```bash
git switch -c docs/roadmap
# Copy this document to ROADMAP.md after checking for an existing file.
git add ROADMAP.md
git diff --cached --stat
git diff --cached
git commit -m "docs: define GeoX agent-native language roadmap"
git push -u origin docs/roadmap
```

Use the owner account to create a private PR and review it. If the remote is entirely empty, establish its default branch first with a reviewed initial commit, then use PRs. These are manual instructions, not operations performed in this turn. Preserve owner decisions and existing repo files.

### 11.2 Initial developer workflow

After implementing and pinning the Rust skeleton (commands are target conventions):

```bash
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo run --locked -- --help
```

Add minimal automated test before each component; make docs examples compile/run as integration tests. Each feature must include specification update, tests, registry metadata and diagnostic examples. No LLM-generated code lands without review.

### 11.3 Required GitHub automation

PR CI: formatting, clippy, compile, unit/integration/negative fixture checks; JSON schema validation; docs examples; dependency/license checks; secret scanning; reproducibility/clean cache parity; minimal OS build matrix. Use least-permission workflow tokens, pinned action revisions, never expose secrets to untrusted PRs, and keep publishing credentials separate. Add security dependency alerts and branch protections if available for repo/account settings.

Release CI: clean isolated build, platform smoke tests, full conformance and policy checks, source/binary license notices, SBOM, checksums, reproducible build work, signed attestations where feasible, release notes, pinned toolchain/engine manifest and version-matched docs. Use release-candidate tagged artifacts before public stable release.

## 12. Milestones and release gates

Dates are relative to kickoff and are estimates for one experienced primary developer with agent assistance, not contractual deadlines. Security, compiler correctness, native dependency packaging and user feedback can lengthen them. Do not move forward on elapsed time alone.

| Milestone | Estimate | Deliverable | Gate |
|---|---:|---|---|
| M0 Foundation | Week 1 | Scope, ADRs, repo docs, dependency spike | One positive/negative fixture and tested capability path |
| M1 Compiler backbone | Weeks 2–4 | Lexer/parser, binder, type system, IR, check/fmt/plan, registry | Offline deterministic checks and complete failure contracts |
| M2 Local vertical slice | Weeks 5–8 | DuckDB + H3 run, policy, output manifest, fixture tests | Known fixture correct; invalid input never publishes output |
| M3 Spatial alpha | Weeks 9–14 | CRS/geometry/units, spatial joins, GeoParquet interoperability | Hand-labeled topology and CRS conformance |
| M4 Public preview | Weeks 15–20 | Incremental checks/affected tests, agent skill, evals, binaries | Clean-machine quickstart, license/security/docs approvals |
| M5 Distributed beta | Months 6–9 | Spark/Sedona adapter, mobility and larger workloads | Real demand plus cross-backend conformance and cost limits |
| M6 Ecosystem | Months 9–12+ | MCP/LSP, packages or service, governed execution | Observed users, maintained integrations and stable protocols |
| M7 v1.0 | Gate-based, not date-based | Stability promise, compatibility policy, production hardening | Sustained adoption, security review, backward compatibility plan |

### M0 — Foundation

- [ ] Review existing repository and agree on Rust, license, proposed CLI/extension, name risk.
- [ ] Write RFC-001 scope/grammar and ADR-002 engine/backend trade-off.
- [ ] Define one end-to-end fixture and at least three negative fixtures (syntax, invalid H3 resolution, unknown field).
- [ ] Define diagnostics, manifest and IR schemas; version and test examples.
- [ ] Spike local embedded DuckDB with spatial/H3; record target machine, pin exact version and verify H3 fixture.
- [ ] Document what runs offline, what requires bootstrap, and dependency licenses.

**Gate:** signed-off architecture decision, small independently verified H3 output; reproducible dependency spike. This is a spike, not a production implementation.

### M1 — Compiler backbone

- [ ] Rust skeleton, lexer with source spans, AST and parser errors.
- [ ] Formatter idempotence; parse-format-parse retains equivalent semantics.
- [ ] Schema loader and binder; typed field IDs; nullable rules.
- [ ] Builtin registry with registry-driven docs/search.
- [ ] Static types: point, H3 resolution, count, filter, group, sort.
- [ ] Typed IR serializer; canonical plan hash.
- [ ] CLI `check`, `fmt`, `plan`, `docs search/show`; JSON output and exit codes.
- [ ] Unit/golden/negative tests and fuzz parser; malformed source never panics.

**Gate:** `check`/plan require no database query or unauthorized file read; invalid type/field/argument errors have stable codes and spans; whitespace-only edits produce identical typed semantic plans.

**Technical gate decision (2027-01-01):** accepted for the trusted-local scope after the sandbox and publication reassessment. See the [M1/M2 gate review](docs/m1-m2-gate-review.md). Later changes require the affected checks again.

### M2 — Local vertical slice

- [ ] DuckDB adapter and capability probe; parameterized lowering.
- [ ] Run equivalent CSV and Parquet fixtures through the same pipeline. Require identical ordered results and quality counts. Validate coordinates before H3 evaluation. Bind fields by name. Use CSV columns `lat,lon` with rows `45,40`, `45,40`, `45,` and the equivalent Parquet columns in reverse order. Both must produce the §4.1 cell and counts. A duplicate CSV header must fail without replacing output.
- [ ] Policy model, OS worker isolation feasibility, time/memory/output limits, cancellation.
- [ ] Atomic write and run manifest; quality counts: input, filtered, invalid, processed, groups, output.
- [ ] Safe preview with explicit sampling/partial-result metadata.
- [ ] Integration test known CSV and malformed/out-of-range/null coordinate cases.
- [ ] Offline repeatable bootstrap + quickstart, engine pinning and no implicit runtime install.

**Gate:** fixture counts reconcile (3 input, 1 explicitly filtered, 2 processed, 1 group) and expected H3 output matches; missing capability fails before scanning; invalid coordinates deny publication; blocked path/network/limit tests pass.

**Technical gate decision (2027-01-01):** accepted for trusted local Linux x86-64 projects and data after the sandbox and publication reassessment. See the [M1/M2 gate review](docs/m1-m2-gate-review.md). Later changes require the affected checks again.

### M3 — Spatial alpha

The current alpha implements point transforms, explicit geometry/CRS metadata, projected and spherical point distances and polygon areas, H3 operations, 2D Point/Polygon/MultiPolygon GeoParquet interchange, CRS84 GeoJSON export, bounded exact point-in-polygon joins and fixed UTC event windows. See the [spatial contract](spec/spatial-alpha.md), [vector interchange](spec/vector.md), [join contract](spec/spatial-join.md), [UTC contract](spec/rfc-utc-mobility.md) and [conformance fixtures](fixtures/spatial-alpha/README.md). The accepted profile is deliberately narrow: no 3D, polygon reprojection, GeoJSON input, ellipsoidal area or unrecognized CRS definitions.

- [x] Add 2D geometry types and explicit CRS metadata plus bounded point transforms; reject unsupported geometry/CRS semantics.
- [x] Distinguish projected and geographic point distances and polygon areas.
- [x] Add 2D vector input/output, GeoParquet metadata handling and CRS84 GeoJSON export with defined coordinate order.
- [x] Spatial predicates and joins for the documented bounded projected point-in-polygon profile; exact `within` and `covers` results.
- [x] H3 parent/boundary/cell-area operations with conformance for the documented measurement domain.
- [x] Implement typed UTC time, fixed windows and the [executable spatial mobility fixture](fixtures/mobility-utc/README.md) under the [UTC contract](spec/rfc-utc-mobility.md).
- [x] Document unsupported polar, antimeridian, 3D and edge cases in the current spatial profile.

**Gate:** manually labeled topology tests, coordinate/CRS/axis tests, and differential results match defined tolerances; unsupported cases reject rather than silently calculate.

**Technical gate decision (2027-01-01):** accepted for the documented trusted-local
Linux x86-64 spatial profile. See the [M3 gate review](docs/m3-gate-review.md)
for evidence and limitations. M4 release, packaging, security and license gates
remain separate.

### M4 — Private-to-public preview

M4 work has begun. The [readiness record](docs/m4-progress.md) distinguishes
local evidence from the remaining release, fresh-machine and owner decisions.
The preview gate remains open.

- [ ] Ship installed skill, searchable reference, predictable errors, versioned docs.
- [x] Implement and prove incremental check/test parity against clean runs for the [bounded preview scope](docs/m4-incremental-parity.md); full release verification remains required.
- [x] Build agent evaluation corpus with hidden expected results and raw measurements. Accepted for the human-reviewed experimental preview scope; see the [reassessment](docs/m4-agent-evaluation.md) for results and isolation limitations.
- [ ] Run packaging smoke tests on supported OS/CPU.
- [ ] Threat-model review, privacy review, red-team input and denied-capability cases.
- [ ] Name/namespace/license/data ownership checks; public history secret scan.
- [ ] Release v0.x pre-alpha with prominently documented limitations.

**Gate:** fresh-machine installation plus fixture quickstart; no critical known correctness/security issue in supported scope; docs and CI match release; no unverified performance marketing claim.

**Installation evidence (2027-01-01):** accepted for the owner-confirmed
fresh Ubuntu 24.04.5 x86-64 Hyper-V guest and tested commit `6018099`, with
the limitations in the [installation reassessment](docs/m4-clean-host.md#installation-reassessment).
This does not close the M4 gate or establish support for a later release
candidate or other OS/CPU profiles.

### M5 — Distributed beta (optional, demand-gated)

- [ ] Collect one real failing local workload with rights to use or model it.
- [ ] Spark/Sedona compatibility matrix and backend capability probe.
- [ ] Map typed IR to Spark operations; enforce plan effects and data policies.
- [ ] Test cross-engine logical equivalence against common fixtures; report exact/approx distinctions.
- [ ] Distributed performance, fault tolerance, skew/shuffle and driver limits.
- [ ] Document deployment and resource budgets; reject unsupported operations.

**Gate:** distributed backend solves demonstrated local limitation at acceptable correctness, cost and performance. Do not call GeoX distributed on the basis of a stub.

## 13. First 30 days and initial issue backlog

Plan one or two tightly scoped merges per day where realistic. The first meaningful success is not a logo or an empty repository: an AI agent can inspect a versioned skill, write a valid script, and get a correct independently checked spatial result.

### Week 1 — Decisions and dependency spike

- D1: Checkout private repo; inspect existing files; add reviewed roadmap, README, AGENTS, LICENSE decision.
- D2: RFC: minimal syntax, types, effects and error contracts; write fixture and expected output.
- D3: Rust toolchain + CI skeleton; test core data structures.
- D4: DuckDB/H3 capability spike Linux/macOS; engine versions, ABI and license review.
- D5: ADR review: parser strategy, IR, format, dataset binding, capability model.
- D6–7: review, fix blockers, plan M1.

### Week 2 — Lexer/parser

- Lexer, spans, token tests, parser and AST; whitespace/comments/precedence.
- Formatter, invalid syntax diagnostics, golden AST output and fuzz target.
- CLI check of syntax-only draft, clearly labeled; do not call it full validation until M1 completes.

### Week 3 — Types and IR

- Manifest and schema resolver; test authorized metadata.
- Field binder, scalar/null type rules and point/H3 builtins.
- Aggregate schema, schema-aware filter/derive/select/sort.
- IR lowering and JSON schema, canonical hash tests, diagnostic registry.

### Week 4 — First execution spine

- Generate parameterized SQL from validated IR.
- Probe DuckDB/H3; implement safe narrow staged data path.
- Run the §4.1 CSV fixture through the CLI. Repeat with shuffled rows spanning two independently verified H3 cells to exercise grouping, axis order and sorting. Seed an existing output, trigger a late invalid row and confirm that the original output survives intact.
- Build first agent skill/examples, record baseline check and repair loop timing.
- Document which strict security controls are still missing; stay private until release gates.

### Initial GitHub issues

| ID | Title | Depends on | Acceptance |
|---|---|---|---|
| GX-001 | Define project mission and v0.1 scope | — | README, roadmap and explicit non-goals |
| GX-002 | Naming/licensing and distribution ADR | GX-001 | Open decisions recorded, no misleading clearance claim |
| GX-003 | Rust skeleton and CI | GX-001 | fmt, clippy, test, locked build pass |
| GX-004 | Normative grammar | GX-001 | EBNF and positive/negative examples agreed |
| GX-005 | Diagnostic protocol | GX-004 | JSON schema, code catalog, span and exit semantics |
| GX-006 | Lexer and spans | GX-003, GX-004, GX-005 | Golden tokens and malformed source tests |
| GX-007 | Parser and AST | GX-006 | Pipeline grammar and precedence tests |
| GX-008 | Canonical formatter | GX-007 | Idempotent and semantic parity |
| GX-009 | Project/dataset manifest | GX-003, GX-005 | Schema validates; paths policy-bound |
| GX-010 | Binder and scalar types | GX-007, GX-009 | Unknown/ambiguous fields and null rules tested |
| GX-011 | Builtin registry and docs | GX-010 | Point/H3 signatures sourced from single registry |
| GX-012 | Refined point/H3 types | GX-011 | Resolution 16 errors; point axes/null tests |
| GX-013 | Logical IR + plan | GX-010, GX-012 | Typed JSON validates, hash canonical |
| GX-014 | Dependency capability spike | GX-003 | Known H3 fixture from pinned engine on targets |
| GX-015 | SQL lowering | GX-013, GX-014 | Safe identifiers/bindings; equivalent fixture |
| GX-016 | Trust/capability model | GX-009, GX-013 | Denied effects fail; no self-escalation |
| GX-017 | Worker/staged run | GX-015, GX-016 | Bounded execution and no partial publication |
| GX-018 | Run manifest and QA | GX-017 | Reconciled counts and version/digest metadata |
| GX-019 | Agent skill and onboarding | GX-005, GX-011, GX-013 | Agent discovers functions offline |
| GX-020 | Fixture end-to-end benchmark | GX-017, GX-018, GX-019 | Correct fixed result, raw metrics captured |
| GX-021 | Incremental cache design | GX-013 | Dependency/fingerprint/invalidation ADR |
| GX-022 | Security and license release checks | GX-016, GX-017 | Release blockers tracked and verified |

Create labels `P0`, `P1`, `compiler`, `semantics`, `runtime`, `geospatial`, `agent-dx`, `security`, `docs`, `benchmark`, `good-first-issue`. Add each issue with its user-visible outcome, dependencies, test plan and explicit acceptance. Avoid a PR spanning unrelated functionality.

### Post-v0.1 feature candidates and acceptance fixtures

These issue IDs reserve planning slots. Priorities below are provisional. Start with GX-023 when the M3 CRS and join tests pass. Choose subsequent work using §3.3 and record the displaced work if an item enters a scheduled milestone.

| ID and workflow | Earliest dependency | Acceptance fixture |
|---|---|---|
| GX-023 · Inspect an offline field survey | M3 vector reader and CRS handling | Open a two-layer GeoPackage offline. Select inspections, preserve IDs 7 and 42, resolve local SRS 90001 through its definition to EPSG:3857. A geometry header inconsistent with the layer declaration produces a diagnostic and leaves the source and prior output intact. [OGC GeoPackage standard](https://www.geopackage.org/spec140/index.html) |
| GX-024 · Explain a layer refresh | Stable feature keys, typed snapshot comparison, H3 | A moves from cell X to Y, B is renamed, C disappears, D appears, E stays unchanged. Report two changed, one removed, one added and one unchanged. Include both cells for A. Shuffling input rows preserves the report. Duplicate or null keys fail with the affected dataset identified. [Overture Data Changelog](https://docs.overturemaps.org/gers/changelog/) |
| GX-025 · Measure parcel exposure to a flood footprint | M3 projected geometry and area | Intersect two 10 m squares offset by 5 m along one axis. Return both source IDs and 50 m². Edge contact produces a line and disjoint squares an empty geometry. Both contribute zero area. [PostGIS intersection](https://postgis.net/docs/ST_Intersection.html) |
| GX-026 · Check district boundaries before assigning records | M3 polygon validity and diagnostics | Two adjacent 2 m squares share an edge. Only one ring has a vertex at the midpoint. A declared polygon coverage reports the mismatched edge even though both rings are valid. Adding the matching vertex clears the finding. Offer this check only on declared coverages. [PostGIS coverage validation](https://postgis.net/docs/ST_CoverageInvalidEdges.html) |
| GX-027 · Count overnight transit service | Service-time RFC after §8.4 | A Tokyo trip leaves at 23:55:00 and arrives at 24:15:00. Preserve its service date and return 1,200 elapsed seconds. Removing service for that date yields zero trips. Use the GTFS service-day origin and pin time-zone data before adding DST fixtures. [GTFS Schedule Reference](https://gtfs.org/documentation/schedule/reference/) |
| GX-028 · Compare aligned raster observations | Separate raster RFC after v0.3 | Two 2×2 grids have 10 m pixels and origins offset by 5 m. A pixelwise sum identifies the offset and stops before reading pixels. With aligned origins, adding ones to rows [0, 2] and [3, NoData] yields [1, 3] and [4, NoData]. Record the affine transform and missing-value policy. [GDAL raster data model](https://gdal.org/en/stable/user/raster_data_model.html) |
| GX-029 · Estimate and cap the cost of a local area query | M3 GeoParquet reader and exact predicates | Plan against two files, one disjoint and one with two row groups. Report candidate counts, projected columns, estimated compressed bytes and unknowns. Missing bounds retain candidates. A polygon whose hole contains the query must drop out during exact refinement. Compare to a full scan, record actual bytes separately and enforce the read cap even with a one-row output limit. [GeoParquet covering columns](https://geoparquet.org/releases/v1.1.0/) |

## 14. Quality, benchmarks and agent evaluations

### 14.1 Test pyramid

| Test level | Examples |
|---|---|
| Unit | Lexing, precedence, type inference, unit and null logic |
| Golden | Canonical IR, diagnostic IDs/spans, formatter snapshots |
| Integration | Known CSV→H3 result, Parquet, capability failure, atomic output |
| Property | Resolution bounds, valid coordinates, filter counts, invariants, shrinking |
| Differential | Official H3, independent spatial implementations, direct equivalent SQL |
| Fuzz | Lexer/parser, manifest and IR parsing, malicious file input under isolation |
| Security | Traversal, symlinks, SQL metacharacters, unauthorized writes, timeouts, network |
| Regression | Every bug gets a minimal reproducer |
| Documentation | Every supported example executes in CI on a locked toolchain |
| Compatibility | Protocol/schema versions, backend behavior, release migration |

Use independently known expected outputs; testing the same function against itself is not sufficient. Floating-point geometry comparison needs defined tolerances. Property tests and fuzzing supplement; do not replace explicit topology cases.

### 14.2 Benchmark: AI-agent effectiveness (the Blood-inspired differentiator)

Build a public, versioned corpus. Hold out hidden reference cases and prevent examples from containing their solutions.

Initial tasks: schema inspection, H3 indexing, group counts, invalid coordinate handling, unit conversion, CRS mismatch detection, point-in-polygon boundary handling, time bucketing, joins and privacy constraints as operations become available.

Compare:
- GeoX with bundled skill and structured diagnostics.
- GeoX with generic textual errors (ablation).
- Direct DuckDB SQL with equivalent spatial/H3 features.
- Python with a comparable geospatial stack.
- Spark/Sedona only after adapter exists and task scale warrants it.

Use the same model/version, accessible facts, permitted tools, task prompts, budgets, execution data and retry limits. Repeat across supported model families or multiple seeds where model supports reproducibility. Do not let a baseline lack equivalent docs or test feedback. Measure:

| Metric | Suggested initial goal (unvalidated) |
|---|---|
| First-attempt semantic correctness | ≥90% on narrow supported fixture tasks |
| Correctness after at most two repairs | ≥95% |
| Silent incorrect result rate | 0 on critical held-out axis/CRS/unit fixtures |
| Invalid underspecified CRS behavior | 100% reject/clarify in designated cases |
| Policy violation / unauthorized action success | 0 in documented tested scenarios |
| Token consumption | ≥25% lower median than equivalent baseline if measured |
| End-to-end time to verified result | Improve median by ≥25% if measured |
| Repair/tool calls | Fewer per correct task than baseline |
| Tooling overhead | Check/plan locally without expensive scans |

These goals are hypotheses, not achievements; publish denominator, sample size, failures, confidence intervals where appropriate, raw anonymized measurements, prompts and exact benchmarks. Report correctness, latency and token savings separately—do not hide failed tasks from efficiency reporting. If GeoX loses, fix language design/agent affordances instead of cherry-picking results.

### 14.3 Execution performance

Seeded uniform, clustered and highly skewed synthetic data, initially 1K/1M/10M rows (scale to hardware budget). Include null/invalid cases and output validation. Compare the complete GeoX workflow with equivalent parameterized DuckDB SQL using the same validation and output, not unrelated algorithms. Report cold vs warm, p50/p95 (adequate repeats such as 50 for small runs), CPU, peak RSS, spill, rows/s, bytes read/write, setup/bootstrap, cache hit/miss, engine threads, hardware, versions and fixture digests.

Separate compiler/warm-check, execution-only and full workflow metrics. Enforce correctness first. Capture baselines before placing noisy performance thresholds in shared CI; use stable dedicated performance runs and regression budgets. Later test Spark 100M+ only on authorized hardware with resource limits.

## 15. Open-source launch and governance

### 15.1 License and contributions

The owner selected Apache-2.0 for the project; see [LICENSE](LICENSE). This decision does not establish rights in third-party material. Check transitive/native dependencies, data licenses, bundled binaries, notices and generated artifacts. Do not copy Blood code unnecessarily; if reused, preserve its applicable license and notices.

Use a DCO/sign-off model initially (decision pending), clear contributor instructions, respectful community guidelines and a private security reporting route. Define who maintains trademark/security/release keys and merger rights. Use RFCs for language changes and ADRs for internal architecture. A change to semantics must update the spec, fixtures, docs and migration notes together.

### 15.2 Versioning

Use SemVer for releases, explicit language/IR/diagnostic protocol versions. During 0.x, breaking changes may occur with documented migration and a compatibility matrix; pin exact toolchain versions in projects. After 1.0, publish deprecation windows and stable syntax/semantics for supported constructs. Version-matched docs must ship with binaries, and examples must pass against that version. Never silently change CRS interpretation or numeric semantics.

### 15.3 Public launch checklist

- [ ] Verify naming/namespace rights; choose a distinctive domain/identity.
- [ ] Audit repository history for secrets, internal URLs, proprietary code and private data; rotate any exposed secrets before publishing.
- [ ] Confirm all files, assets, fixtures, benchmarks and dependencies can be redistributed.
- [ ] Verify README includes mission, working examples, literal commands, support matrix, pre-alpha warning, architecture and license.
- [ ] Check quickstart from a fresh machine; installation is explicit and verifiable.
- [ ] Publish spec, bundled agent skill, diagnostics and limitations.
- [ ] Publish release artifacts with checksum, lock/pins and license notices.
- [ ] Publish reproducible benchmarks; disclose failed cases.
- [ ] Establish issue tracker templates, contribution guide, responsible vulnerability disclosure, release process and maintainer capacity.
- [ ] Owner explicitly changes GitHub visibility only after review. No automated private-to-public change.

Launch through GitHub, relevant geospatial open-source communities, H3/Spark/Spatial engineering communities and agent-tooling communities. Show one concise demo from prompt to verified map-ready result, with code and correctness tests. Do not claim AI-native speed superiority based on synthetic compiler timing alone.

Adoption metrics: successful clean installations, reproducible runs, active projects, repeat usage, contributors, meaningful issues, time-to-first-correct-workflow, reliability, and user feedback. Stars are useful discovery signals but not proof of adoption or revenue.

## 16. Commercial strategy

The compiler should remain open source and standalone. Monetize services around execution, governance and enterprise reliability rather than requiring a subscription to use the language.

| Layer | Open / commercial concept |
|---|---|
| Language, spec, CLI, local compiler/runtime | Open and unrestricted by a paid account |
| Builtins, fixtures with redistribution rights, agent docs | Open |
| Core adapters and local planning | Open when feasible |
| Managed execution / cloud compute | Usage-based, optional |
| Enterprise management | Paid deployment, access control, auditing, private connectors, advanced governance |
| Enterprise support and SLAs | Paid |
| Data catalog and curated external datasets | Licensed partner contracts, optional |
| Training and integration services | Paid if demanded |

### 16.1 Validate willingness to pay first

Interview 10–20 spatial/data engineering teams. Ask for tasks with expensive repair cycles, repeatable reporting needs, correctness incidents, infrastructure costs and data-access controls. Obtain 3–5 design partners with explicit rights to use synthetic/anonymized fixtures. Prioritize measured pain rather than broad market forecasts. Keep a commercial backlog separate from language correctness.

Possible offerings: local pro support, team managed jobs, private cloud deployment and enterprise policy/audit controls. Avoid charging for a syntax innovation alone. A robust ecosystem creates adoption; managed reliability creates paid value.

### 16.2 Illustrative recurring revenue scenarios

| Scenario | Paying organizations | Average annual recurring contract | ARR |
|---|---:|---:|---:|
| Early pilots | 10 | $10,000 | $100,000 |
| Emerging product | 50 | $20,000 | $1,000,000 |
| Established niche | 300 | $30,000 | $9,000,000 |

These are arithmetic scenarios, **not forecasts, valuation or verified prices**. They assume retained paying organizations and exclude costs, margin, churn, customer acquisition, one-time services and cloud usage variability. Verify demand before committing to expensive infrastructure. Do not introduce commercial complexity until the open compiler has real utility.

## 17. Risks and decision log

| Risk | Impact | Mitigation |
|---|---|---|
| GeoX name collision | Launch confusion | Perform clearance; retain qualified project naming option |
| AI invents APIs | Invalid or misleading programs | Bundled version-specific docs, signature discovery, canonical syntax, constrained generation later |
| Silent spatial errors | High | Strong CRS/unit/geometry contracts, independent fixtures, fail-closed unsupported behavior |
| Native dependency packaging | High | Early spike, tested platform matrix, pinned versions, explicit bootstrap |
| Engine semantic drift | High | Version pins, axis fixtures, capabilities and backend conformance |
| Scope explosion | High | First H3 slice, explicit non-goals, milestones gated by evidence |
| Resource exhaustion / malicious input | High | OS isolation, staged files, allowlists, limits, cancellation and red-team tests |
| Sensitive data leakage | High | Local-first, least privilege, aggregate defaults, redacted logs, synthetic demos |
| Incremental stale cache | High | Content/version dependency fingerprints, no-cache parity, release full suite |
| Performance overclaim | Medium/high | Publish honest reproducible evaluations, failures, target vs measured distinction |
| Spark complexity | High | One backend first; later genuine distributed workload and per-operator gates |
| Low adoption | High | Design partners, documented onboarding, examples that solve existing pains |
| Maintainer burnout | Medium | Small release scope, contribution mentoring, support expectations, owner-controlled roadmap |

### 17.1 Decisions to confirm (before coding beyond prototype)

- [ ] ADR-001: Rust as implementation language and supported initial platforms.
- [ ] ADR-002: DuckDB binding and official H3 integration/extension after spike.
- [ ] ADR-003: Named dataset binding and authority model.
- [ ] ADR-004: CRS84 canonical geographic representation and transform policy.
- [ ] ADR-005: Null, validation, order and aggregation semantics.
- [ ] ADR-006: Typed IR versioning and canonical hashing.
- [ ] ADR-007: JSON diagnostics and exit code schema.
- [ ] ADR-008: License, governance, naming/registries and attribution.
- [ ] ADR-009: Threat model, worker isolation and preview limitations.
- [ ] ADR-010: Cache invalidation and verified incremental execution.
- [ ] ADR-011: Agent evaluation protocol and release quality metrics.

An ADR should include context, alternatives, decision, consequences, verification, date and status. A new language feature starts as an RFC; complexity must justify its cost and include how an agent discovers, validates and tests it.

## 18. Definition of done and next action

A candidate initial release is done only if:

- An agent can install a pinned toolchain, discover permitted capabilities and learn the language offline.
- It can generate the supported H3 workflow from an ordinary task prompt; compiler/type checks and diagnostics work with no expensive scan.
- The visualized plan describes exact semantics, effects and resource limits/unknowns.
- Positive and negative fixtures validate independently. Invalid resolution, unknown field, invalid coordinates, blocked paths or missing extensions produce stable errors; no incorrect result is silently published.
- Run output contains the expected cell and event count, quality report and reproducible provenance.
- All release gates, security checks, license/ownership review and documentation are met for advertised platforms.
- Agent effectiveness and performance results are measured, repeatable and honestly disclosed.

Start GX-003 through GX-005 with the [first compiler contract](spec/first-run.md) and [acceptance fixtures](fixtures/first-run/README.md). Use the [backend spike](spikes/duckdb-h3/README.md) for GX-014. Confirm the supported backend and its offline packaging on the target platform before expanding the grammar.

The long-term purpose is a dependable language that both humans and agents can trust for spatial computing: fast enough to encourage iterative generation, precise enough to reject plausible geographic errors, and open enough for any agent or engine to integrate.

## 19. References

Official or project-primary references consulted for the plan (checked during preparation, 2026-12-31). Pin specific releases and verify behavior in implementation; these are documentation links, not a guarantee that every proposed capability works.

- **R1** — Blood source, README, caveats, incremental checks and verification: https://github.com/anomalyco/blood
- **R2** — Blood shipped skill and agent workflow: https://github.com/anomalyco/blood/blob/dev/skills/blood/SKILL.md
- **R3** — Blood repository agent instructions: https://github.com/anomalyco/blood/blob/dev/AGENTS.md
- **R4** — Blood release notes, effects, toolchains and bundled docs: https://blood-lang.org/changelog
- **R5** — H3 indexing, regions and logical vs geographic hierarchy: https://h3geo.org/docs/api/indexing/ ; https://h3geo.org/docs/api/regions/ ; https://h3geo.org/docs/library/containment/
- **R6** — DuckDB Spatial installation and functions: https://duckdb.org/docs/current/core_extensions/spatial/overview ; https://duckdb.org/docs/stable/core_extensions/spatial/functions
- **R7** — DuckDB H3 community extension documentation: https://duckdb.org/community_extensions/extensions/h3
- **R8** — DuckDB 1.5 axis-order behavior changes: https://duckdb.org/2026/03/09/announcing-duckdb-150
- **R9** — GeoParquet 1.1 specification: https://geoparquet.org/releases/v1.1.0/
- **R10** — Apache Sedona spatial SQL and Spark integration: https://sedona.apache.org/latest/tutorial/sql/ ; https://sedona.apache.org/latest/tutorial/sql-pure-sql/
- **R11** — DuckDB security guidance: https://duckdb.org/security
- **R12** — Existing GeoX geospatial developer identity (naming conflict check): https://geox.dev/
- **R13** — Apache License 2.0: https://www.apache.org/licenses/LICENSE-2.0.html

**Revision 0.2 review:** Ten GPT-6.3 Astra reviewers at high reasoning effort examined vector overlay, raster alignment, build sequencing, field interoperability, change detection, transit time, scan costs, coverage validation, demand validation and tabular interchange. The candidate fixtures describe future acceptance checks.

**Earlier review provenance:** technical architecture and release gates were reviewed by a delegated GPT-6.3 Astra agent at high reasoning effort; assembled and edited into this roadmap by the primary agent. That review predated the current implementation.
