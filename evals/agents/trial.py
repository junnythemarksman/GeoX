"""Prepare a fresh private evaluator directory before collecting any answers."""

import argparse
import hashlib
import json
import secrets
import tempfile
from pathlib import Path

import corpus


def packet(key):
    # Explicit allowlist. Keep the evaluator's task ID and other prompts out.
    return json.dumps(dict(instructions=corpus.PUBLIC["instructions"],
                           task=corpus.TASKS[key]), indent=2).encode() + b"\n"


def commitment(seed):
    """Bind every prompt, input file and independent answer before grading."""
    cases = {}
    for key in corpus.TASKS:
        if key in corpus.DECISIONS:
            cases[key] = corpus.DECISIONS[key]
            continue
        cases[key] = []
        with tempfile.TemporaryDirectory(prefix="geox-cases-") as tmp:
            project = Path(tmp)
            for expected in corpus.prepare(project, key, seed):
                inputs = {p.name: hashlib.sha256(p.read_bytes()).hexdigest()
                          for p in project.iterdir()}
                cases[key].append(dict(inputs=inputs, expected=expected))
    bundle = dict(prompts={k: packet(k).decode() for k in corpus.TASKS},
                  corpus_version=corpus.VERSION,
                  ordered=sorted(corpus.ORDERED), cases=cases, version=corpus.PUBLIC["version"])
    return hashlib.sha256(seed + json.dumps(bundle, sort_keys=True).encode()).hexdigest()


def prepare(root):
    root.mkdir(mode=0o700)
    seed = secrets.token_bytes(32)
    (root / "seed").write_bytes(seed)
    (root / "packets").mkdir()
    for key in corpus.TASKS:
        (root / "packets" / f"{key}.json").write_bytes(packet(key))
    capture = {key: [] for key in corpus.TASKS}
    (root / "replies.json").write_text(json.dumps(capture, indent=2) + "\n")
    (root / "cases.sha256").write_text(commitment(seed) + "\n")


def verify(root, actual):
    if (root / "cases.sha256").read_text() != actual + "\n":
        raise ValueError("seed or corpus differs from prepared trial")
    if {p.name for p in (root / "packets").iterdir()} != {f"{k}.json" for k in corpus.TASKS}:
        raise ValueError("prompt packet list differs from prepared trial")
    for key in corpus.TASKS:
        if (root / "packets" / f"{key}.json").read_bytes() != packet(key):
            raise ValueError("prompt packet differs from prepared trial")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="new directory on the evaluator host")
    prepare(parser.parse_args().directory)
