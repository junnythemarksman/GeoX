"""Check and time two trusted GeoX builds with identical CLIs. See h3-cache.md."""

import argparse
from collections import Counter
import json
import os
from pathlib import Path
import platform
import random
import statistics
import subprocess
import tempfile

from compare_geospatial_baselines import h3_index
import weather as w

FIRST_RUN = w.ROOT / "fixtures/first-run"
POINTS = ("137.000,35.250", "135.500,34.750", "139.750,35.750")
ARMS = ("before", "after")
BAD_ROWS = ("NaN,35", "139,inf", "139,-inf", "181,35", "139,-91")


def project(folder):
    folder.mkdir()
    (folder / "out").mkdir()
    main = (FIRST_RUN / "main.geox").read_text().replace("resolution: 2", "resolution: 4")
    policy = (FIRST_RUN / "geox.toml").read_text().replace("10485760", "67108864")
    (folder / "main.geox").write_text(main)
    (folder / "geox.toml").write_text(policy)


def generate(folder, name, cell):
    if name == "weather":
        folder.mkdir()
        w.generate(folder, 2000)
        if any(cell(x, y) != expected for (x, y), expected in w.CELLS.items()):
            raise w.Failure("h3_reference")
        return folder / "weather.csv", *w.expected(w.reference(), 2000)
    project(folder)
    source = folder / "pings.csv"
    n = 250_000 if name.endswith("_250") else 1_000_000
    rng = random.Random(42)
    groups = Counter()
    with source.open("x") as stream:
        stream.write("lon,lat\n")
        for i in range(n):
            line = (rng.choice(POINTS) if name.startswith("repeated")
                    else f"139.{i % 1000:03},35.{i // 1000:03}")
            stream.write(line + "\n")
            groups[cell(*map(float, line.split(",")))] += 1
    rows = [dict(cell=k, events=v) for k, v in sorted(groups.items())]
    counts = dict(input=n, processed=n, filtered=0, invalid=0, output=len(rows), groups=len(rows))
    return source, rows, counts


def controls(root, builds, report):
    folder = root / "invalid"
    project(folder)
    for kind, cli in builds.items():
        argv = [cli, "run", "main.geox", "--output", "out/result.json", "--json"]
        for suffix in BAD_ROWS:
            (folder / "pings.csv").write_text("lon,lat\n" + "139,35\n" * 8195 + suffix + "\n")
            sample = {}
            raw = w.measure(argv, folder, sample, {"GEOX_WORKER": str(cli.with_name("geox-worker"))})
            code = w.parse_json(raw, "error")["diagnostics"][0]["code"]
            if sample["exit_code"] != 5 or code != "GX-DATA-001" or any((folder / "out").iterdir()):
                raise w.Failure("late_error_control")
            report["controls"].append(dict(kind=kind, suffix=suffix, exit_code=5, code=code))


def check(cli, folder, case, expected, sample):
    output = folder / "out/result.json"
    output.unlink(missing_ok=True)
    result = w.measured_run(cli, folder, sample)
    run = result["run"]
    if any(w.encode(r["counts"]) != w.encode(case["counts"]) for r in (result, run)):
        raise w.Failure("counts")
    digest = w.digest(output)
    semantic = run["plan"]["semantic_hash"]
    if (run["input"]["hash"] != case["input_hash"]
            or case.setdefault("semantic_hash", semantic) != semantic
            or case.setdefault("output_hash", digest) != digest or run["output"]["hash"] != digest
            or w.encode(w.parse_json(output.read_bytes(), "output")) != w.encode(expected)):
        raise w.Failure("output_or_hash")


def series(root, names, builds, cell, report):
    # The short cases alternate workloads. Balance both orders of the builds
    # within each workload position. Index zero is an untimed warm-up pair.
    expected = {}
    for name in names:
        source, expected[name], counts = generate(root / name, name, cell)
        report["cases"][name] = dict(input_hash=w.digest(source), counts=counts, samples=[])
    for i in range(report["samples_per_arm"] + 1):
        first_before = i % 2 == 1 if len(names) == 1 else i % 4 in (1, 2)
        for name in names if i % 2 else reversed(names):
            case = report["cases"][name]
            for kind in ARMS if first_before else reversed(ARMS):
                sample = dict(kind=kind, index=i)
                if i:
                    case["samples"].append(sample)
                check(builds[kind], root / name, case, expected[name], sample)
    for name in names:
        case = report["cases"][name]
        before, after = ([s["wall_ns"] / 1e6 for s in case["samples"] if s["kind"] == kind]
                         for kind in ARMS)
        case["median_before_ms"] = statistics.median(before)
        case["median_after_ms"] = statistics.median(after)
        case["ratio_of_medians"] = case["median_before_ms"] / case["median_after_ms"]
        case["median_of_paired_ratios"] = statistics.median(
            x / y for x, y in zip(before, after, strict=True)
        )


def benchmark(args, report):
    builds = dict(before=args.before, after=args.after)
    hashes = report["hashes"]
    for kind, cli in builds.items():
        hashes[kind + "/geox"] = w.digest(cli)
        hashes[kind + "/geox-worker"] = w.digest(cli.with_name("geox-worker"))
    if (hashes["before/geox"] != hashes["after/geox"]
            or hashes["before/geox-worker"] == hashes["after/geox-worker"]):
        raise w.Failure("need_identical_cli_and_different_workers")
    hashes["libh3.so"] = w.digest(args.h3)
    hashes["libduckdb.so"] = w.digest(args.duckdb)
    cell = h3_index(str(args.h3))
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        os.sched_setaffinity(0, {args.cpu})
        for name in ("repeated", "unique", "weather"):
            series(root, [name], builds, cell, report)
        os.sched_setaffinity(0, {args.control_cpu})
        controls(root, builds, report)
        series(root, ["repeated_250", "unique_250"], builds, cell, report)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("before", "after", "h3", "duckdb"):
        parser.add_argument(name, type=lambda value: Path(value).resolve())
    parser.add_argument("--samples", type=int, choices=range(1, 9), default=8)
    cpus = sorted(os.sched_getaffinity(0))
    parser.add_argument("--cpu", type=int, choices=cpus, default=cpus[0])
    parser.add_argument("--control-cpu", type=int, choices=cpus, default=cpus[0])
    args = parser.parse_args()
    host = dict(cpu=args.cpu, control_cpu=args.control_cpu, architecture=platform.machine(),
                kernel=platform.release().split("-")[0], logical_cpus=os.cpu_count(),
                python=platform.python_version())
    report = dict(schema_version=1, ok=False, samples_per_arm=args.samples, host=host,
                  hashes={}, controls=[], cases={}, command_timeout_s=w.COMMAND_TIMEOUT_S)
    try:
        benchmark(args, report)
        report["ok"] = True
    except w.Failure as error:
        report["error"] = str(error)
    except (OSError, ValueError, KeyError, TypeError, IndexError, RuntimeError,
            subprocess.SubprocessError):
        report["error"] = "setup_command_or_report"
    print(json.dumps(report, indent=2, allow_nan=False))
    return 0 if report["ok"] else 1


if __name__ == "__main__":
    raise SystemExit(main())
