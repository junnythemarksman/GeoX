"""Run the first milestone's acceptance cases against a built GeoX CLI."""

import argparse
import json
import shutil
import subprocess
import tempfile
from pathlib import Path

FIXTURES = Path(__file__).resolve().parent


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
            if code and code not in [entry["code"] for entry in report["diagnostics"]]:
                raise ValueError(f"{program}: expected {code}, got {report}")
            return report

        (project / "pings.csv").unlink()
        for command in ("check", "plan"):
            invoke(command, "main.geox", 0)
        for program, code in [
            ("invalid-resolution.geox", "GX-TYPE-001"),
            ("unknown-field.geox", "GX-BIND-001"),
            ("nullable-input.geox", "GX-TYPE-002"),
        ]:
            invoke("check", program, 2, code)
        invoke("check", "invalid-syntax.geox", 2, "GX-PARSE-001")

        manifest = (project / "geox.toml").read_text()
        for dataset, expected in [
            ("pings.csv", "expected.json"),
            ("reordered.csv", "expected.json"),
            ("multi-cell.csv", "multi-cell.expected.json"),
            ("pings.parquet", "expected.json"),
        ]:
            if dataset.endswith(".parquet"):
                parquet_manifest = manifest.replace("pings.csv", "pings.parquet").replace('"csv"', '"parquet"')
                (project / "geox.toml").write_text(parquet_manifest)
            else:
                shutil.copyfile(FIXTURES / dataset, project / "pings.csv")
            output.unlink(missing_ok=True)
            report = invoke("run", "main.geox", 0)
            multi = dataset == "multi-cell.csv"
            expected_counts = {
                "input": 4 if multi else 3, "filtered": 1, "invalid": 0,
                "processed": 3 if multi else 2, "groups": 2 if multi else 1,
                "output": 2 if multi else 1,
            }
            for key, value in expected_counts.items():
                if report["counts"][key] != value:
                    raise ValueError(f"{dataset}: expected {key}={value}, got {report}")
            if json.loads(output.read_text()) != json.loads((FIXTURES / expected).read_text()):
                raise ValueError(f"Unexpected records for {dataset}")

        (project / "geox.toml").write_text(manifest)
        previous = output.read_bytes()
        for dataset, code in [
            ("invalid-coordinate.csv", "GX-DATA-001"),
            ("duplicate-header.csv", "GX-SCHEMA-001"),
        ]:
            shutil.copyfile(FIXTURES / dataset, project / "pings.csv")
            invoke("run", "main.geox", 5, code)
            if output.read_bytes() != previous:
                raise ValueError(f"{dataset} replaced the prior output")
    print("First-run CLI acceptance cases passed.")


if __name__ == "__main__":
    main()
