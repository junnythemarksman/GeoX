# Incremental static checks

Rust callers can keep one `geox::incremental::Session` per project and trust
boundary. The caller supplies a diagnostic filename and an immutable buffer
snapshot on **every** check. Use an absolute manifest path if the working
directory can change.

```rust
use geox::incremental::{Session, Status};

let mut session = Session::new("fixtures/first-run/geox.toml");
let source = b"from pings |> select lon";
let first = session.check("example.geox", source);
let second = session.check("example.geox", source);
assert!(first.result.is_ok());
assert_eq!(second.result, first.result);
assert_eq!(second.types, Status::Hit);
```

`Check.result` shares the typed program or the complete ordered diagnostics.
`Check.syntax` and `Check.types` report reuse separately.

| Status | Meaning |
|---|---|
| `Cold` | No result available for this filename and phase, including after eviction |
| `SourceChanged` | The source bytes differ, including comments and whitespace |
| `ManifestChanged` | The validated manifest bytes or resolved manifest changed |
| `Hit` | Reused this phase's result, including any diagnostics and byte spans |
| `Skipped` | Syntax or manifest errors blocked binding and type checking |
| `TooLarge` | The filename, source or manifest exceeded an admission limit |
| `Disabled` | `Session::uncached(path)` runs each reached phase afresh |

The session stores up to eight filenames in least-recently-used order, one
revision each. Syntax reuse requires the exact filename and bytes. Every
successful parse, including a syntax hit, goes through the ordinary
[manifest checks](manifest.md) again. Type reuse also requires equality of
both the bytes read by that loader and the full validated manifest, including
schema order, requested policy and resolved paths. A manifest error discards
the typed entry and is never cached. No timestamp is trusted. A session
belongs to its running compiler and builtin registry. Nothing is serialized
or shared across processes.

Filenames over 512 bytes and sources over 32 KiB bypass both caches.
Manifests over 32 KiB bypass type reuse. The same applies when their resolved
dataset paths and policy roots total over 256 KiB per entry, counting each
occurrence in platform path bytes. Even a short relative root expands to
include the project directory. Checks reporting over 32 diagnostics retain
no entry. These limits govern cache admission only. They impose no additional
language limits and give no hard ceiling on heap use during checking or
retention. A caller can retain shared results beyond eviction. Treat source
buffers, manifests and diagnostics as sensitive.

As with a clean check, concurrent edits can change paths during validation
or produce a mixed manifest read. Keep a stable project for a point-in-time
answer. Static checks never scan datasets or confer execution authority.
The CLI remains uncached. The session does not select runtime tests or
reuse plans, worker results or grants.

Run `cargo test --locked -p geox --test it incremental` for comparisons
against clean library checks and the first-run CLI fixtures. Release
verification still requires the complete suites.
