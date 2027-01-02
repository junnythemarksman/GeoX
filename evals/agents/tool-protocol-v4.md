# Agent broker v4 development profile

This profile changes `search` argument validation and error recovery. It is
separate from the frozen [v3 trial](tool-protocol-v3.md): v3 evidence must be
replayed with v3 files. Unknown actions remain denied, and only approved CLI
commands can be dispatched. Search values are bounded to 256 UTF-8 bytes,
must be nonempty and printable, and are passed as a single argument after an
option terminator. Invalid search values yield a recoverable feedback object.

The experimental [public comparison runner](codex_transport_public_v4.py)
used `persistent` and `replay` modes against the same v4 broker. Its live
entrypoint is now disabled because native-tool isolation was not established. Replay
uses a new ephemeral model thread per turn and explicitly sends previous
feedback and actions. It does not preserve hidden model context and accepts
only the public development task selection. Never use it with v3 held-out
packets or describe its output as an independent held-out trial.

The [development report](../../docs/agent-usability-v4-development.md)
records the public checks, token measurements and evidence-review limits.
