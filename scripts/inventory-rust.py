"""Emit declared Cargo package licenses for the locked Linux x86-64 graph.

This is inventory evidence, not an SBOM for a compiled artifact or a license
clearance. It omits native libraries and dependencies outside the root lockfile.
"""

import hashlib
import json
import os
from pathlib import Path
import subprocess


ROOT = Path(__file__).resolve().parents[1]
TARGET = "x86_64-unknown-linux-gnu"
env = {**os.environ, "RUSTC_WRAPPER": "", "CARGO_NET_OFFLINE": "true"}
result = subprocess.run(
    ["cargo", "metadata", "--locked", "--offline", "--format-version", "1",
     "--filter-platform", TARGET],
    cwd=ROOT, env=env, check=True, capture_output=True,
)
metadata = json.loads(result.stdout)
workspace = set(metadata["workspace_members"])
packages = sorted(
    ({"name": p["name"], "version": p["version"], "license": p["license"],
      "source": p["source"], "workspace": p["id"] in workspace}
     for p in metadata["packages"]),
    key=lambda p: (p["name"], p["version"], p["source"] or ""),
)
print(json.dumps({
    "version": 1,
    "target": TARGET,
    "cargo_lock_sha256": hashlib.sha256((ROOT / "Cargo.lock").read_bytes()).hexdigest(),
    "packages": packages,
}, indent=2, sort_keys=True))
