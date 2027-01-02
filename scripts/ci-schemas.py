"""Check the installed GeoX payload and validate reports against its schemas."""

import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from jsonschema import Draft202012Validator


def check_bounded_payload(prefix):
    """Keep model collectors, guest launchers and trial data out of the install."""
    root = Path(__file__).resolve().parents[1]
    copied = {
        Path("libexec/geox") / name: root / "scripts" / name
        for name in ("geox_preview_entry.py", "geox_trusted.py", "geox_bounded.py",
                     "check_trusted_launcher.py", "check_aggregate_parent.py", "volume_preflight.py")
    }
    # A self-consistent SHA256SUMS alone cannot identify missing notices or
    # additional evaluation files. Check the allowed paths independently.
    references = """
        LICENSE THIRD_PARTY_NOTICES.md Cargo.lock rust-toolchain.toml skills/geox/SKILL.md
        docs/install-linux.md docs/numerical-area.md docs/worker-lockdown.md
        docs/evidence/third-party-notice-draft.md docs/evidence/source-notice-draft.md
        docs/evidence/cargo-inventory-linux-x86_64.json docs/evidence/LICENSES-cargo.md
        docs/evidence/LICENSES-native.md spec/grammar.ebnf
    """.split()
    fixtures = """
        README.md acceptance.py geox.toml main.geox expected.json pings.csv pings.parquet
        reordered.csv multi-cell.csv multi-cell.parquet multi-cell.expected.json
        duplicate-header.csv invalid-coordinate.csv invalid-coordinate.parquet
        invalid-resolution.geox invalid-syntax.geox nullable-input.geox unknown-field.geox
    """.split()
    references.extend(f"fixtures/first-run/{name}" for name in fixtures)
    notices = Path("docs/runtime-notices")
    references.append(notices / "SHA256SUMS")
    for line in (root / notices / "SHA256SUMS").read_text().splitlines():
        name = line.split("  ", 1)[1]
        if not name or Path(name).name != name or name == "..":
            raise ValueError("invalid runtime notice path")
        references.append(notices / name)
    for pattern in ("spec/*.md", "spec/schemas/*.json"):
        references.extend(source.relative_to(root) for source in root.glob(pattern))
    copied.update({Path("share/geox") / name: root / name for name in references})
    expected = set(copied) | {Path(name) for name in (
        "SHA256SUMS", "share/geox/versions.json", "bin/geox", "bin/locyx", "lib/libduckdb.so",
        "libexec/geox/geox", "libexec/geox/geox-worker",
    )}
    actual = set()
    for path in prefix.rglob("*"):
        name = path.relative_to(prefix)
        if path.is_symlink():
            if name not in (Path("bin/geox"), Path("bin/locyx")) or path.readlink() != Path("../libexec/geox/geox_preview_entry.py"):
                raise ValueError(f"unexpected installation symlink: {name}")
        elif path.is_dir():
            continue
        elif not path.is_file() or name in (Path("bin/geox"), Path("bin/locyx")):
            raise ValueError(f"unexpected installation file type: {name}")
        actual.add(name)
    if expected != actual:
        raise ValueError(f"unexpected installation inventory difference: {sorted(expected ^ actual)}")
    for name, source in copied.items():
        if (prefix / name).read_bytes() != source.read_bytes():
            raise ValueError(f"installed file differs from its source: {name}")


def main(prefix, cli=None):
    if cli is not None:
        check_bounded_payload(prefix)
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
        public = prefix / "bin/locyx"
        versions = json.loads((share / "versions.json").read_bytes())
        skill = report("agent", "skill", program=public)["skill"]
        if (skill["path"] != "skills/geox/SKILL.md"
                or skill["markdown"] != (share / skill["path"]).read_text(encoding="utf-8")
                or any(skill[key] != versions[key] for key in ("compiler", "language"))):
            raise ValueError("public agent skill differs from the installed guide or versions")
        validators["schema-v1"].validate(report("schema", "pings", program=public)["schema"])
        capabilities = report("agent", "capabilities", program=public)["capabilities"]
        validators["capabilities-v1"].validate(capabilities)
        if any(capabilities[key] != versions[key] for key in ("compiler", "language", "ir", "diagnostics")):
            raise ValueError("public capabilities disagree with installed versions")
        review = report("agent", "review", "main.geox", program=public)["agent_review"]
        validators["agent-review-v1"].validate(review)
        for verb, term in (("search", "resolution"), ("show", "h3"),
                           ("stage", "spatial_join"), ("diagnostic", "GX-PARSE-001")):
            validators["docs-v1"].validate(report("docs", verb, term, program=public)["docs"])
        plan = report("plan", "main.geox", program=public)["plan"]
        validators["ir-v5"].validate(plan["ir"])
        if (review["status"] != "unknown" or "authorization" not in review["unknowns"]
                or review["semantic_hash"] != plan["semantic_hash"]):
            raise ValueError("static review must identify the plan and leave authorization unresolved")
        preview = report("preview", "main.geox", "--limit", "1")
        validators["preview-v2"].validate(preview["preview"])
        run = report("run", "main.geox", "--output", "out/result.json")
        validators["run-v4"].validate(run["run"])
        if run["run"]["plan"]["semantic_hash"] != review["semantic_hash"]:
            raise ValueError("executed synthetic fixture differs from reviewed plan")
    print("Installed GeoX report schemas passed for", cli)


if __name__ == "__main__":
    main(Path(sys.argv[1]).resolve(strict=True),
         Path(sys.argv[2]).resolve(strict=True) if len(sys.argv) > 2 else None)
