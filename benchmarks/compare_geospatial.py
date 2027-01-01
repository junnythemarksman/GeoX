"""Compare three fresh-process weather workflows on Linux. See compare_geospatial.md."""

import argparse
import itertools
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile

import weather as w

BASELINES = Path(__file__).resolve().with_name("compare_geospatial_baselines.py")
ENGINES = ("geox", "python", "duckdb")


def command(args, engine):
    if engine == "geox":
        return ([args.geox, "run", "main.geox", "--output", "out/result.json", "--json"],
                {"GEOX_WORKER": str(args.geox.with_name("geox-worker"))})
    return [sys.executable, "-IB", BASELINES, engine, args.h3, args.duckdb], {}


def control(args, engine, case, project):
    w.generate(project, 1)
    path = project / "weather.csv"
    header, *lines = path.read_text().splitlines()
    hot = case == "invalid_hot_point"
    i = next(i for i, row in enumerate(lines) if (int(row.split(",")[-1]) >= 300) == hot)
    fields = lines[i].split(",")
    if case == "malformed_cold_time":
        fields[3] = "2024-02-30T00:00:00Z"
    else:
        fields[1] = "1e999" if case == "overflow_cold_lon" else "999"
    lines[i] = ",".join(fields)
    path.write_text("\n".join([header, *lines]) + "\n")
    argv, env = command(args, engine)
    sample = {}
    data = w.parse_json(w.measure(argv, project, sample, env), "control")
    output = project / "out/result.json"
    if case == "filtered_point":
        rows, counts = w.expected(w.reference(), 1)
        if (sample["exit_code"] or w.encode(w.parse_json(output.read_bytes(), "rows")) != w.encode(rows)
                or w.encode(data["counts"] if engine == "geox" else data) != w.encode(counts)):
            raise w.Failure("unexpected_filter_result")
        return "success"
    if sample["exit_code"] != 5 or any(output.parent.iterdir()):
        raise w.Failure("unexpected_publication_or_exit")
    if engine == "geox":
        code = data["diagnostics"][0]["code"]
        expected = "GX-DATA-001" if hot else "GX-SCHEMA-002"
    else:
        code = data["error"]
        expected = "point" if hot else "input_or_query"
    if code != expected:
        raise w.Failure("wrong_error")
    return code


def run(args, project, sample, groups, report):
    engine = sample["engine"]
    if engine == "geox":
        versions, policy = w.workflow(args.geox, project, sample, groups, report["hashes"])
        if versions != report.setdefault("versions", versions):
            raise w.Failure("versions_changed")
        sample["policy"] = policy
        del sample["stage"]
    else:
        copies = sample["copies"]
        sample["input_bytes"] = w.generate(project, copies)
        sample["input_hash"] = w.digest(project / "weather.csv")
        argv, env = command(args, engine)
        result = w.measure(argv, project, sample, env)
        if sample["exit_code"]:
            raise w.Failure("baseline_exit")
        rows, counts = w.expected(groups, copies)
        output = project / "out/result.json"
        if w.encode(w.parse_json(result, "counts")) != w.encode(counts):
            raise w.Failure("counts")
        if w.encode(w.parse_json(output.read_bytes(), "output")) != w.encode(rows):
            raise w.Failure("records")
        sample.update(counts=counts, output_hash=w.digest(output), output_bytes=output.stat().st_size)
    key = str(sample["copies"])
    if report["inputs"].setdefault(key, sample["input_hash"]) != sample["input_hash"]:
        raise w.Failure("different_inputs")
    sample["ok"] = True


def benchmark(args, report):
    files = [w.EXAMPLE / p for p in ("main.geox", "geox.toml", "weather.csv", "open-meteo.json")]
    files += [Path(__file__), BASELINES, Path(w.__file__), w.CHECKS, w.ROOT / "Cargo.lock",
              args.geox, args.geox.with_name("geox-worker"), args.duckdb, args.h3]
    report["hashes"] = {p.name: w.digest(p) for p in files}
    if (report["hashes"]["weather.csv"] != "sha256:c969933f10f53a4c77deec1cbace9c4096cb641fdf36007d0bf7d3d8326e6d07"
            or report["hashes"]["open-meteo.json"] != "sha256:659a6357d68ec30ab8556aab82bb7b9ff556ba0b2f7b0bd11063695541c163c1"):
        raise w.Failure("fixture_changed")
    groups = w.reference()
    for case in ("invalid_hot_point", "malformed_cold_time", "overflow_cold_lon", "filtered_point"):
        for engine in ENGINES:
            check = dict(case=case, engine=engine)
            report["controls"].append(check)
            with tempfile.TemporaryDirectory() as tmp:
                check["outcome"] = control(args, engine, case, Path(tmp))
    for copies in w.COPIES:
        orders = itertools.cycle(itertools.permutations(ENGINES))
        for index in range(1, args.samples + 1):
            for engine in next(orders):
                sample = dict(engine=engine, copies=copies, index=index, ok=False)
                report["samples"].append(sample)
                with tempfile.TemporaryDirectory() as tmp:
                    run(args, Path(tmp), sample, groups, report)
    report["ok"] = True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("geox", "h3", "duckdb"):
        parser.add_argument(name, type=lambda p: Path(p).resolve())
    parser.add_argument("--samples", type=int, default=6, choices=range(1, 51))
    args = parser.parse_args()
    report = dict(schema_version=1, ok=False, samples=[], controls=[], inputs={}, seed=w.SEED,
                  samples_per_size_per_engine=args.samples, timeout_s=w.COMMAND_TIMEOUT_S,
                  host=dict(python=platform.python_version(), architecture=platform.machine(),
                            kernel=platform.release().split("-")[0], logical_cpus=os.cpu_count()))
    try:
        benchmark(args, report)
    except w.Failure as error:
        report["error"] = str(error)
    except (OSError, ValueError, TypeError, KeyError, IndexError, subprocess.SubprocessError):
        report["error"] = "setup_command_or_report"
    report["unattempted"] = args.samples * len(w.COPIES) * len(ENGINES) - len(report["samples"])
    print(json.dumps(report, sort_keys=True, indent=2, allow_nan=False))
    return 0 if report["ok"] else 1


if __name__ == "__main__":
    sys.exit(main())
