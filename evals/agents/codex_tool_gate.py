"""Fail closed on synthetic Codex tool-inventory evidence.

An empty top-level tools field is insufficient: embedded additional tool
metadata must also be empty. This gate does not establish real-provider
behavior, and successful fake-provider evidence is not a complete security
attestation.
"""
import json
import sys


def check(value):
    expected = {"scope", "initial_tools", "resumed_tools",
                "initial_embedded_tool_names", "resumed_embedded_tool_names"}
    if type(value) is not dict or value.keys() != expected or value["scope"] != "fake_provider_initial_and_resume":
        raise ValueError("invalid tool inventory evidence")
    for name in expected - {"scope"}:
        if value[name] != []:
            raise ValueError("model-visible tool metadata is present")


def main():
    raw = sys.stdin.buffer.read(65537)
    if len(raw) > 65536:
        raise SystemExit("oversized tool inventory evidence")
    try:
        check(json.loads(raw))
    except (ValueError, TypeError, KeyError):
        raise SystemExit("tool inventory not empty or invalid; do not start held-out collection") from None
    print("Synthetic tool inventory is empty; additional security review is still required.")


if __name__ == "__main__":
    main()
