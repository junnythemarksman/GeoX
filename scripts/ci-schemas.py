"""Validate reports from an installed GeoX against the schemas it ships."""

import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from jsonschema import Draft202012Validator


def main(prefix, cli=None):
    share = prefix / "share/geox"
    cli = cli or prefix / "bin/geox"
    validators = {}
    for path in (share / "spec/schemas").glob("*.json"):
        schema = json.loads(path.read_bytes())
        Draft202012Validator.check_schema(schema)
        validators[path.stem] = Draft202012Validator(schema)

    def report(*args, status=0, program=None):
        process = subprocess.run(
            [program or cli, *args, "--json"], cwd=project,
            stdout=subprocess.PIPE, timeout=30,
        )
        if process.returncode != status:
            raise RuntimeError(f"{args} exited {process.returncode}, expected {status}")
        data = json.loads(process.stdout)
        validators["diagnostics-v1"].validate(data)
        if data["ok"] != (status == 0):
            raise ValueError(f"{args} reported inconsistent status")
        return data

    with tempfile.TemporaryDirectory() as tmp:
        project = Path(tmp) / "project"
        shutil.copytree(share / "fixtures/first-run", project)
        (project / "out").mkdir()
        report("check", "invalid-resolution.geox", status=2)
        for verb, term in (("search", "resolution"), ("show", "h3")):
            validators["docs-v1"].validate(report("docs", verb, term)["docs"])
        for verb, term in (("stage", "spatial_join"), ("diagnostic", "GX-PARSE-001")):
            validators["docs-v1"].validate(report("docs", verb, term)["docs"])
        validators["schema-v1"].validate(report("schema", "pings")["schema"])
        validators["capabilities-v1"].validate(report("agent", "capabilities")["capabilities"])
        validators["agent-review-v1"].validate(report("agent", "review", "main.geox")["agent_review"])
        (project / "review-blocked.geox").write_text("from pings\n|> sort lon\n")
        blocked = report("agent", "review", "review-blocked.geox")["agent_review"]
        validators["agent-review-v1"].validate(blocked)
        if blocked["status"] != "blocked" or not blocked["blockers"]:
            raise ValueError("agent review missed known execution blockers")
        # Static agent tools must work through the public installed wrapper too.
        public = prefix / "bin/geox"
        validators["schema-v1"].validate(report("schema", "pings", program=public)["schema"])
        validators["capabilities-v1"].validate(
            report("agent", "capabilities", program=public)["capabilities"])
        validators["agent-review-v1"].validate(
            report("agent", "review", "main.geox", program=public)["agent_review"])
        for verb, term in (("stage", "spatial_join"), ("diagnostic", "GX-PARSE-001")):
            validators["docs-v1"].validate(report("docs", verb, term, program=public)["docs"])
        plan = report("plan", "main.geox")["plan"]
        validators["ir-v5"].validate(plan["ir"])
        preview = report("preview", "main.geox", "--limit", "1")
        validators["preview-v2"].validate(preview["preview"])
        run = report("run", "main.geox", "--output", "out/result.json")
        validators["run-v4"].validate(run["run"])
    print("Installed GeoX report schemas passed for", cli)


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(strict=True),
         Path(sys.argv[2]).resolve(strict=True) if len(sys.argv) > 2 else None)
