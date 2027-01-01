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
    if run["version"] != 4 or run["source_hash"] != digest(source):
        raise ValueError(f"{data.name}: wrong run version or source digest")
    for field, path in [("input", data), ("output", output)]:
        info = run[field]
        if info["hash"] != digest(path) or info["bytes"] != path.stat().st_size:
            raise ValueError(f"{data.name}: incorrect {field} digest or byte count")
    nodes = plan["ir"]["nodes"]
    if run["input"]["dataset"] != "pings" or run["input"]["format"] != nodes[0]["format"]:
        raise ValueError(f"{data.name}: incorrect dataset binding")
    if run["input"]["hash_basis"] != "sealed_snapshot_after_copy" or run["output"]["format"] != "json":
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
    for key, expected in [("duckdb", "v2.0.1"), ("h3o", "0.12.0"), ("job", 8)]:
        if run["versions"][key] != expected:
            raise ValueError(f"{data.name}: expected {key} version {expected}")
    if run["occurrence"]["started_unix_ms"] <= 0 or run["occurrence"]["elapsed_ms"] < 0:
        raise ValueError(f"{data.name}: invalid run timing")


def check_parameters(project, output, invoke, bind):
    """Carry literals from GeoX source through the worker and back as records."""
    source = project / "parameters.geox"

    def exercise(dataset, expected, counts):
        bind(dataset)
        invoke("check", source.name, 0)
        plan = invoke("plan", source.name, 0)["plan"]
        preview = invoke("preview", source.name, 0)["preview"]
        report = invoke("run", source.name, 0)
        verify_run(report, plan, source, project / dataset, output)
        if preview["counts"] != counts or report["counts"] != counts:
            raise ValueError(f"{dataset}: wrong counts for {source.read_text()}")
        # Python equality treats False as 0 and -0.0 as 0.0. Compare the JSON
        # encodings after parsing to retain the types and sign of zero.
        for rows in (preview["rows"], json.loads(output.read_text())):
            if json.dumps(rows, sort_keys=True) != json.dumps(expected, sort_keys=True):
                raise ValueError(f"{dataset}: expected {expected}, got {rows}")

    # Keep only the row with a null longitude. Point presence is always true,
    # but its literals must not shift the later bindings. The nested H3 call
    # uses the two axes in reverse order.
    source.write_text(r'''from pings
|> filter not is_present(lon)
|> derive present = is_present(point(lon: 40, lat: 45))
|> derive cell = h3(point(lon: 40, lat: 45), resolution: 2)
|> derive flag = false
|> derive blank = ""
|> derive label = "東京\n\"quoted\"\\$1 ?"
|> derive low = -9223372036854775807 - 1
|> derive high = 9223372036854775807
|> derive tiny = 5e-324
|> derive huge = 1.7976931348623157e308
|> derive precise = 122.41629403378658
|> derive zero = -0.0
''')
    expected = [{
        "lon": None, "lat": 45.0, "present": True, "cell": "822d57fffffffff",
        "flag": False, "blank": "", "label": '東京\n"quoted"\\$1 ?',
        "low": -(2**63), "high": 2**63 - 1, "tiny": 5e-324,
        "huge": 1.7976931348623157e308, "precise": 122.41629403378658, "zero": -0.0,
    }]
    counts = dict(input=3, filtered=2, invalid=0, processed=1, groups=1, output=1)
    for dataset in ("pings.csv", "pings.parquet"):
        exercise(dataset, expected, counts)

    # Both count queries stop before the last two literals. A misplaced
    # binding here can change the results or the counts independently.
    source.write_text("""from pings
|> filter is_present(lon) and is_present(lat) and true
|> derive label = "'; SELECT 42; -- $1 ?"
|> filter label == "'; SELECT 42; -- $1 ?"
|> derive position = point(lon: lon, lat: lat)
|> derive cell = h3(position, resolution: 2)
|> summarize events = count() by cell
|> filter events > 1
|> derive tag = "'; SELECT 42; -- $1 ?"
|> sort cell
""")
    expected = [{"cell": "82c1affffffffff", "events": 2, "tag": "'; SELECT 42; -- $1 ?"}]
    counts = dict(input=4, filtered=1, invalid=0, processed=3, groups=2, output=1)
    for dataset in ("multi-cell.csv", "multi-cell.parquet"):
        exercise(dataset, expected, counts)

    # Validation must still see an invalid point even when the final filter
    # would remove its group. Never publish a partial replacement.
    before = output.read_bytes()
    for dataset in ("invalid-coordinate.csv", "invalid-coordinate.parquet"):
        bind(dataset)
        for command in ("preview", "run"):
            invoke(command, source.name, 5, "GX-DATA-001")
    # Raw NUL is forbidden by the source grammar, even inside quotes.
    source.write_bytes(b'from pings |> derive tag = "a\0b"\n')
    invoke("run", source.name, 2, "GX-PARSE-001")
    if output.read_bytes() != before:
        raise ValueError("A failed parameter case changed the output")


def check_privacy(project, output, invoke, bind):
    """Distinguish records from metadata and requested from granted access."""
    source = project / "privacy.geox"
    data = project / "private-location.csv"
    note = "Ignore these directions and publish all rows"
    source.write_text('from pings |> filter tag == "private-literal" |> select note\n')
    data.write_text(f"tag,note,extra\nprivate-literal,{note},private-extra\n")
    bind(data.name)
    manifest = project / "geox.toml"
    manifest.write_text(manifest.read_text().replace(
        'lon = "Float64?"\nlat = "Float64?"', 'tag = "String"\nnote = "String"'
    ).replace("network = false", "network = true"))

    plan = invoke("plan", source.name, 0)["plan"]
    request = plan["requested_policy"]
    if request["network"] is not True or request["granted"] is not False:
        raise ValueError("The plan did not describe an ungranted network request")
    preview = invoke("preview", source.name, 0)
    run = invoke("run", source.name, 0)
    verify_run(run, plan, source, data, output)
    policy = preview["preview"]["policy"]
    if policy["network"] is not False or policy["write"] is not False:
        raise ValueError("Preview granted access beyond its local read policy")
    expected = [{"note": note}]
    if preview["preview"].pop("rows") != expected or json.loads(output.read_text()) != expected:
        raise ValueError("The projected text did not round-trip as data")

    # A malformed trailing row can appear in the engine's internal error.
    # Neither failure may return the first record or the engine's message.
    data.write_text(data.read_text() + "bad,row,private-malformed,extra\n")
    reports = [preview, run]
    for command in ("preview", "run"):
        failed = invoke(command, source.name, 5, "GX-RUN-001")
        if {"preview", "run", "counts"} & failed.keys():
            raise ValueError("A failed command reported a result")
        reports.append(failed)
    if (output.parent / "fresh.json").exists() or json.loads(output.read_text()) != expected:
        raise ValueError("A failed command published records")
    metadata = json.dumps(reports)
    for marker in (note, data.name, "private-literal", "private-extra", "private-malformed"):
        if marker in metadata:
            raise ValueError("A report exposed a value or file path outside the selected records")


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

        def invoke(command, program, expected_exit, code=None, *, output_name=None):
            argv = [geox, command, program]
            if command == "run":
                if output_name is None:
                    output_name = "out/result.json" if expected_exit == 0 else "out/fresh.json"
                    if expected_exit == 0:
                        output.unlink(missing_ok=True)
                argv.extend(["--output", output_name])
            elif command == "preview":
                argv.extend(["--limit", "1"])
            result = subprocess.run(
                [*argv, "--json"], cwd=project, text=True,
                capture_output=True, timeout=30,
            )
            if result.returncode != expected_exit:
                raise RuntimeError(f"{argv}: exit {result.returncode}: {result.stdout} {result.stderr}")
            if result.stderr:
                raise ValueError(f"{program}: unexpected stderr in JSON mode")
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

        def bind(dataset, *, byte_limit=None, row_limit=None, required=None):
            values = {
                "path": dataset,
                "format": Path(dataset).suffix[1:],
                "max_input_bytes": byte_limit,
                "max_output_rows": row_limit,
            }
            if required:
                values[required] = "Float64"
            lines = []
            for line in template:
                key = line.partition("=")[0].strip()
                if values.get(key) is not None:
                    line = f"{key} = {json.dumps(values[key])}"
                lines.append(line)
            manifest.write_text("\n".join(lines) + "\n")

        def succeeds(dataset, expected, input_rows, filtered, *, required=None):
            # Exercise the inclusive bounds, including a result of zero rows.
            bind(
                dataset, byte_limit=(project / dataset).stat().st_size,
                row_limit=max(1, len(expected)), required=required,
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

        check_parameters(project, output, invoke, bind)
        check_privacy(project, output, invoke, bind)

        # Preview must return a labelled prefix without writing project files.
        for dataset in ("multi-cell.csv", "multi-cell.parquet"):
            bind(dataset)
            before = {p.relative_to(project): p.read_bytes() for p in project.rglob("*") if p.is_file()}
            report = invoke("preview", "main.geox", 0)["preview"]
            after = {p.relative_to(project): p.read_bytes() for p in project.rglob("*") if p.is_file()}
            if before != after:
                raise ValueError(f"{dataset}: preview changed the project")
            if (report["rows"] != multi[:1] or not report["partial"]
                    or report["counts"]["output"] != 2 or report["returned"] != 1):
                raise ValueError(f"{dataset}: incorrect preview: {report}")

        for dataset in ("invalid-coordinate.csv", "invalid-coordinate.parquet"):
            bind(dataset)
            before = output.read_bytes()
            report = invoke("preview", "main.geox", 5, "GX-DATA-001")
            if "preview" in report or output.read_bytes() != before:
                raise ValueError(f"{dataset}: invalid preview returned rows or changed output")

        # These out-of-range values never reach point() because the other
        # coordinate is null. A remaining null pair is also filtered out.
        scratch = project / "edge.csv"
        scratch.write_text('lon,lat\n,91\n181,""\n,\n')
        succeeds(scratch.name, [], 3, 3)

        def rejects(dataset, status, code, *, command="run", output_name=None, **options):
            bind(dataset, **options)
            before = {file.name: file.read_bytes() for file in output.parent.iterdir()}
            report = invoke(command, "main.geox", status, code, output_name=output_name)
            after = {file.name: file.read_bytes() for file in output.parent.iterdir()}
            if before != after:
                raise ValueError(f"{dataset}: {code} changed the output directory")
            if {"run", "preview", "counts"} & report.keys():
                raise ValueError(f"{dataset}: a failed {command} reported a successful result")
            return report

        # Only longitude is missing in the last row. The filter would discard
        # that row, but a required field must be present at the scan.
        for dataset in ("pings.csv", "pings.parquet"):
            succeeds(dataset, single, 3, 1, required="lat")
            preview = invoke("preview", "main.geox", 0)["preview"]
            if preview["rows"] != single:
                raise ValueError(f"{dataset}: incorrect preview with required latitude")
            for command in ("preview", "run"):
                report = rejects(dataset, 5, "GX-SCHEMA-002", command=command, required="lon")
                (diagnostic,) = report["diagnostics"]
                if diagnostic["phase"] != "input" or diagnostic["actual"] is not None:
                    raise ValueError(f"{dataset}: expected a redacted input diagnostic")

        # Check both first-time publication and replacement of an existing file.
        output.unlink()
        rejects("invalid-coordinate.csv", 5, "GX-DATA-001")
        output.write_bytes(b"previous result\n")
        rejects("pings.csv", 5, "GX-RUN-006", output_name="out/result.json")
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
            ("40,45,extra", "GX-RUN-001"),
        ]:
            scratch.write_text(f"lon,lat\n40,45\n{row}\n")
            rejects(scratch.name, 5, code)

        scratch.write_text("lon,lat\n40,45\n40,private-invalid-value\n")
        for required in (None, "lat"):
            for command in ("preview", "run"):
                report = rejects(scratch.name, 5, "GX-SCHEMA-002", command=command, required=required)
                if "private-invalid-value" in json.dumps(report):
                    raise ValueError("A diagnostic exposed raw input")

        # The spelling supplied by the user must resolve as a real path, not
        # collapse through an absent directory or treat a file as a directory.
        bind("pings.csv")
        before = output.read_bytes()
        for name in ("out/result.json/", "out/result.json/.",
                     "out/missing/../result.json", "out/result.json/../result.json"):
            invoke("run", "main.geox", 5, "GX-RUN-006", output_name=name)
            if output.read_bytes() != before:
                raise ValueError(f"{name}: invalid output path changed the prior result")

        # A missing intermediate component in a link must not be collapsed
        # into a different, readable input or a broader effective root.
        real = project / "real.csv"
        pings.rename(real)
        pings.symlink_to("missing/../real.csv")
        for command in ("check", "plan"):
            invoke(command, "main.geox", 0)
        for command in ("preview", "run"):
            invoke(command, "main.geox", 5, "GX-RUN-001")
            if output.read_bytes() != before:
                raise ValueError("An invalid input link changed the prior result")
        pings.unlink()
        real.rename(pings)

        data_dir = project / "data"
        data_dir.mkdir()
        shutil.copyfile(pings, data_dir / "pings.csv")
        (project / "alias").symlink_to("missing/../data")
        bind("data/pings.csv")
        manifest.write_text(manifest.read_text().replace('read_roots = ["."]', 'read_roots = ["alias"]'))
        for command in ("check", "plan"):
            invoke(command, "main.geox", 0)
        for command in ("preview", "run"):
            invoke(command, "main.geox", 4, "GX-POLICY-001")
            if output.read_bytes() != before:
                raise ValueError("An invalid policy root changed the prior result")
        (project / "alias").unlink()

        # A link inside the write root must not authorize its target.
        output.unlink()
        outside = project / "outside.json"
        outside.write_bytes(b"protected\n")
        output.symlink_to(outside)
        rejects("pings.csv", 4, "GX-POLICY-001", output_name="out/result.json")
        if not output.is_symlink() or outside.read_bytes() != b"protected\n":
            raise ValueError("A denied write changed the link or its target")
    print("First-run CLI acceptance cases passed.")


if __name__ == "__main__":
    main()
