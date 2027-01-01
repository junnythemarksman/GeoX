"""Run the first milestone's acceptance cases against a built GeoX CLI."""

import argparse
import hashlib
import json
import shutil
import subprocess
import tempfile
from pathlib import Path

FIXTURES = Path(__file__).resolve().parent


def digest(path):
    return "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()


def verify_run(report, plan, source, data, output):
    """Check the worker's report independently against the files and static plan."""
    run = report["run"]
    if run["counts"] != report["counts"]:
        raise ValueError(f"{data.name}: run counts disagree with the summary")
    if run["version"] != 1 or run["source_hash"] != digest(source):
        raise ValueError(f"{data.name}: wrong run version or source digest")
    for field, path in [("input", data), ("output", output)]:
        info = run[field]
        if info["hash"] != digest(path) or info["bytes"] != path.stat().st_size:
            raise ValueError(f"{data.name}: incorrect {field} digest or byte count")
    nodes = plan["ir"]["nodes"]
    if run["input"]["dataset"] != "pings" or run["input"]["format"] != nodes[0]["format"]:
        raise ValueError(f"{data.name}: incorrect dataset binding")
    if run["input"]["hash_basis"] != "descriptor_after_staging" or run["output"]["format"] != "json":
        raise ValueError(f"{data.name}: unexpected hash basis or output format")
    for field, node in [("input", nodes[0]), ("output", nodes[-1])]:
        if run[field]["schema"] != node["output"]:
            raise ValueError(f"{data.name}: {field} schema differs from the plan")
    if run["plan"]["semantic_hash"] != plan["semantic_hash"]:
        raise ValueError(f"{data.name}: geox plan and run disagree on the semantic hash")
    if run["plan"]["operations"] != [node["op"] for node in nodes]:
        raise ValueError(f"{data.name}: unexpected operations in the run report")
    if run["plan"]["effects"] != plan["effects"]:
        raise ValueError(f"{data.name}: run effects differ from the plan")
    policy = run["policy"]
    if not policy["granted"] or policy["network"]:
        raise ValueError(f"{data.name}: unexpected permissions")
    for limit in ("max_input_bytes", "max_output_rows", "timeout_ms"):
        if policy[limit] != plan["requested_policy"][limit]:
            raise ValueError(f"{data.name}: incorrect effective {limit}")
    for key, expected in [("duckdb", "v2.0.1"), ("h3o", "0.12.0"), ("job", 2)]:
        if run["versions"][key] != expected:
            raise ValueError(f"{data.name}: expected {key} version {expected}")
    if run["occurrence"]["started_unix_ms"] <= 0 or run["occurrence"]["elapsed_ms"] < 0:
        raise ValueError(f"{data.name}: invalid run timing")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("geox", help="Path to the built CLI executable")
    args = parser.parse_args()
    geox = Path(args.geox).resolve(strict=True)

    with tempfile.TemporaryDirectory() as tmp:
        project = Path(tmp)
        for source in FIXTURES.iterdir():
            if source.is_file():
                shutil.copy2(source, project / source.name)
        output = project / "out" / "result.json"
        output.parent.mkdir(exist_ok=True)

        def invoke(command, program, expected_exit, code=None):
            argv = [geox, command, program]
            if command == "run":
                argv.extend(["--output", "out/result.json"])
            result = subprocess.run(
                [*argv, "--json"], cwd=project, text=True,
                capture_output=True, timeout=30,
            )
            if result.returncode != expected_exit:
                raise RuntimeError(f"{argv}: exit {result.returncode}: {result.stdout} {result.stderr}")
            report = json.loads(result.stdout)
            if report["ok"] != (expected_exit == 0):
                raise ValueError(f"{program}: inconsistent success flag in {report}")
            if code and code not in [entry["code"] for entry in report["diagnostics"]]:
                raise ValueError(f"{program}: expected {code}, got {report}")
            return report

        pings = project / "pings.csv"
        pings.unlink()
        for command in ("check", "plan"):
            invoke(command, "main.geox", 0)
        for program, code in [
            ("invalid-resolution.geox", "GX-TYPE-001"),
            ("unknown-field.geox", "GX-BIND-001"),
            ("nullable-input.geox", "GX-TYPE-002"),
        ]:
            invoke("check", program, 2, code)
        invoke("check", "invalid-syntax.geox", 2, "GX-PARSE-001")

        shutil.copyfile(FIXTURES / "pings.csv", pings)
        manifest = project / "geox.toml"
        template = manifest.read_text().splitlines()

        def bind(dataset, *, byte_limit=None, row_limit=None):
            values = {
                "path": dataset,
                "format": Path(dataset).suffix[1:],
                "max_input_bytes": byte_limit,
                "max_output_rows": row_limit,
            }
            lines = []
            for line in template:
                key = line.partition("=")[0].strip()
                if values.get(key) is not None:
                    line = f"{key} = {json.dumps(values[key])}"
                lines.append(line)
            manifest.write_text("\n".join(lines) + "\n")

        def succeeds(dataset, expected, input_rows, filtered):
            # Exercise the inclusive bounds, including a result of zero rows.
            bind(
                dataset, byte_limit=(project / dataset).stat().st_size,
                row_limit=max(1, len(expected)),
            )
            plan = invoke("plan", "main.geox", 0)["plan"]
            report = invoke("run", "main.geox", 0)
            expected_counts = {
                "input": input_rows, "filtered": filtered, "invalid": 0,
                "processed": input_rows - filtered, "groups": len(expected),
                "output": len(expected),
            }
            if report["counts"] != expected_counts:
                raise ValueError(f"{dataset}: expected {expected_counts}, got {report}")
            if json.loads(output.read_text()) != expected:
                raise ValueError(f"Unexpected records for {dataset}")
            verify_run(report, plan, project / "main.geox", project / dataset, output)

        single = json.loads((FIXTURES / "expected.json").read_text())
        multi = json.loads((FIXTURES / "multi-cell.expected.json").read_text())
        for dataset in ("pings.csv", "reordered.csv", "pings.parquet"):
            succeeds(dataset, single, 3, 1)
        for dataset in ("multi-cell.csv", "multi-cell.parquet"):
            succeeds(dataset, multi, 4, 1)

        # These out-of-range values never reach point() because the other
        # coordinate is null. A remaining null pair is also filtered out.
        scratch = project / "edge.csv"
        scratch.write_text('lon,lat\n,91\n181,""\n,\n')
        succeeds(scratch.name, [], 3, 3)

        def rejects(dataset, status, code, **limits):
            bind(dataset, **limits)
            before = {file.name: file.read_bytes() for file in output.parent.iterdir()}
            report = invoke("run", "main.geox", status, code)
            after = {file.name: file.read_bytes() for file in output.parent.iterdir()}
            if before != after:
                raise ValueError(f"{dataset}: {code} changed the output directory")
            if "run" in report or "counts" in report:
                raise ValueError(f"{dataset}: a failed run reported a successful result")
            return report

        # Check both first-time publication and replacement of an existing file.
        output.unlink()
        rejects("invalid-coordinate.csv", 5, "GX-DATA-001")
        output.write_bytes(b"previous result\n")
        rejects("duplicate-header.csv", 5, "GX-SCHEMA-001")
        truncated = project / "truncated.parquet"
        truncated.write_bytes((project / "pings.parquet").read_bytes()[:-4])
        rejects(truncated.name, 5, "GX-RUN-001")
        for fmt in ("csv", "parquet"):
            rejects(f"invalid-coordinate.{fmt}", 5, "GX-DATA-001")
            dataset = f"multi-cell.{fmt}"
            size = (project / dataset).stat().st_size
            rejects(dataset, 6, "GX-POLICY-002", byte_limit=size - 1)
            rejects(dataset, 6, "GX-RUN-003", row_limit=1)

        for row, code in [
            ("-181,45", "GX-DATA-001"),
            ("40,NaN", "GX-DATA-001"),
            ("-Infinity,45", "GX-DATA-001"),
            ("40,private-invalid-value", "GX-SCHEMA-002"),
            ("40,45,extra", "GX-RUN-001"),
        ]:
            scratch.write_text(f"lon,lat\n40,45\n{row}\n")
            report = rejects(scratch.name, 5, code)
            if "private-invalid-value" in json.dumps(report):
                raise ValueError("A diagnostic exposed raw input")

        # A link inside the write root must not authorize its target.
        output.unlink()
        outside = project / "outside.json"
        outside.write_bytes(b"protected\n")
        output.symlink_to(outside)
        rejects("pings.csv", 4, "GX-POLICY-001")
        if not output.is_symlink() or outside.read_bytes() != b"protected\n":
            raise ValueError("A denied write changed the link or its target")
    print("First-run CLI acceptance cases passed.")


if __name__ == "__main__":
    main()
