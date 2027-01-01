"""Measure the synthetic first-run workflow with a prebuilt GeoX CLI and worker."""

import argparse
import json
import os
import platform
import re
import runpy
import shutil
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / "fixtures/first-run"
SKILL = ROOT / "skills/geox/SKILL.md"
ACCEPTANCE = FIXTURES / "acceptance.py"
# Use exactly the same independent checks as the acceptance runner.
helpers = runpy.run_path(str(ACCEPTANCE))
digest = helpers["digest"]
verify_run = helpers["verify_run"]
COUNTS = dict(input=3, filtered=1, invalid=0, processed=2, groups=1, output=1)


class Failure(Exception):
    """Only fixed reason codes are suitable for the public report."""


def require(condition, reason):
    if not condition:
        raise Failure(reason)


def correct_counts(counts):
    # In Python True == 1 and False == 0.
    return counts == COUNTS and all(type(value) is int for value in counts.values())


def workflow(cli, project, sample):
    def invoke(stage, *args):
        sample["stage"] = stage
        start = time.perf_counter_ns()
        try:
            result = subprocess.run(
                [cli, *args, "--json"], cwd=project, capture_output=True, timeout=30,
                env=dict(os.environ, GEOX_WORKER=str(cli.with_name("geox-worker"))),
            )
        finally:
            sample["wall_ns"][stage] = time.perf_counter_ns() - start
        if result.returncode:
            sample["exit_code"] = result.returncode
            raise Failure("cli_exit")
        report = json.loads(result.stdout)
        require(report["schema_version"] == 1 and report["ok"] is True
                and report["diagnostics"] == [], "cli_report")
        return report

    # Discover the example before the project exists. Compare to this checkout
    # before using any discovered text as source.
    versions = invoke("version", "--version")["versions"]
    require(versions["language"] == "0.1" and versions["ir"] == 2
            and versions["diagnostics"] == 1
            and re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:-[a-z0-9.-]+)?", versions["compiler"]),
            "version_mismatch")
    skill = invoke("skill", "agent", "skill")["skill"]
    require(skill["schema_version"] == 1 and skill["markdown"] == SKILL.read_text()
            and skill["compiler"] == versions["compiler"]
            and skill["language"] == versions["language"], "skill_mismatch")
    hits = invoke("search", "docs", "search", "resolution")["docs"]["results"]
    require(any(hit["name"] == "h3" for hit in hits), "missing_h3")
    builtin = invoke("example", "docs", "show", "count")["docs"]["builtin"]
    example = builtin["examples"][0]
    require(builtin["name"] == "count" and example == (FIXTURES / "main.geox").read_text()
            and example in skill["markdown"], "example_mismatch")

    source = project / "main.geox"
    data = project / "pings.csv"
    output = project / "out/result.json"
    source.write_text(example)
    shutil.copyfile(FIXTURES / "geox.toml", project / "geox.toml")
    invoke("format", "fmt", "--check", source.name)
    check = invoke("check", "check", source.name)["check"]
    require(check["dataset"] == "pings" and check["output"] == [
        {"name": "cell", "type": "H3Cell<2>"}, {"name": "events", "type": "Int64"},
    ], "check_schema")
    plan = invoke("plan", "plan", source.name)["plan"]
    require([node["op"] for node in plan["ir"]["nodes"]]
            == ["scan", "filter", "derive", "derive", "aggregate", "sort"]
            and re.fullmatch(r"sha256:[0-9a-f]{64}", plan["semantic_hash"])
            and plan["requested_policy"]["granted"] is False, "plan_mismatch")

    shutil.copyfile(FIXTURES / data.name, data)
    expected = json.loads((FIXTURES / "expected.json").read_bytes())
    require(expected == [{"cell": "822d57fffffffff", "events": 2}], "fixture_mismatch")
    preview = invoke("preview", "preview", source.name, "--limit", "1")["preview"]
    require(preview["partial"] is False and preview["rows"] == expected
            and preview["ordered"] is True and preview["returned"] == 1
            and preview["policy"]["write"] is False and preview["policy"]["network"] is False
            and correct_counts(preview["counts"]), "preview_mismatch")
    output.parent.mkdir()
    report = invoke("run", "run", source.name, "--output", "out/result.json")
    require(correct_counts(report["counts"]) and correct_counts(report["run"]["counts"]),
            "counts_mismatch")
    records = json.loads(output.read_bytes())
    require(records == expected and type(records[0]["events"]) is int, "records_mismatch")
    sample["stage"] = "provenance"
    verify_run(report, plan, source, data, output)
    run = report["run"]
    actual = run["versions"]
    require(all(actual[k] == versions[k] for k in ("language", "compiler", "ir"))
            and actual["worker"] == versions["compiler"], "version_mismatch")
    require(type(run["occurrence"]["elapsed_ms"]) is int, "invalid_run_timing")
    for file in (source, data, project / "geox.toml"):
        require(digest(file) == digest(FIXTURES / file.name), "fixture_changed")
    sample.update(
        versions={k: actual[k] for k in ("compiler", "language", "ir", "worker", "job", "duckdb", "h3o")},
        counts=run["counts"], plan_hash=plan["semantic_hash"], output_hash=digest(output),
        input_bytes=data.stat().st_size, output_bytes=output.stat().st_size,
        run_elapsed_ms=run["occurrence"]["elapsed_ms"],
    )


def benchmark(cli, samples):
    report = {
        "schema_version": 1, "benchmark": "first-run", "requested": samples,
        "host": {"os": platform.system(), "release": platform.release().split("-")[0],
                 "architecture": platform.machine(), "logical_cpus": os.cpu_count(),
                 "python": platform.python_version()},
        "samples": [],
    }
    try:
        cli = cli.resolve(strict=True)
        worker = cli.with_name("geox-worker")
        if not cli.is_file() or not worker.is_file():
            raise OSError("Expected the CLI and its matching worker")
        inputs = [FIXTURES / name for name in ("main.geox", "pings.csv", "geox.toml", "expected.json")]
        report["hashes"] = {path.name: digest(path) for path in [
            *inputs, SKILL, ACCEPTANCE, Path(__file__), ROOT / "Cargo.lock",
        ]}
        report["hashes"].update(compiler=digest(cli), worker=digest(worker))
    except OSError:
        report["setup_error"] = "unreadable_executable_or_fixture"
    else:
        for index in range(1, samples + 1):
            sample = {"index": index, "wall_ns": {}, "stage": "setup", "ok": False}
            report["samples"].append(sample)
            start = time.perf_counter_ns()
            try:
                with tempfile.TemporaryDirectory(prefix="geox-bench-") as tmp:
                    workflow(cli, Path(tmp), sample)
                first = report["samples"][0]
                require(all(sample[k] == first[k] for k in ("versions", "plan_hash", "output_hash")),
                        "inconsistent_samples")
                sample.pop("stage")
                sample["ok"] = True
            except Failure as error:
                sample["error"] = str(error)
            except subprocess.TimeoutExpired:
                sample["error"] = "timeout"
            except OSError:
                sample["error"] = "io"
            except (ValueError, KeyError, IndexError, TypeError):
                sample["error"] = "invalid_report_or_provenance"
            sample["total_ns"] = time.perf_counter_ns() - start
            if not sample["ok"]:
                break
    attempted = len(report["samples"])
    passed = sum(s["ok"] for s in report["samples"])
    report.update(ok=passed == samples, passed=passed, failed=attempted - passed,
                  unattempted=samples - attempted)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("geox", type=Path, help="CLI executable with geox-worker beside it")
    parser.add_argument("--samples", type=int, default=5)
    args = parser.parse_args()
    if args.samples < 1:
        parser.error("--samples must be positive")
    report = benchmark(args.geox, args.samples)
    print(json.dumps(report, sort_keys=True, indent=2))
    return 0 if report["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
