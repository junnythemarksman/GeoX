"""Plot the recorded weather benchmark; requires optional Matplotlib."""

import argparse
from collections import defaultdict
import json
from pathlib import Path
import statistics

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt


ROOT = Path(__file__).resolve().parent
DEFAULT = ROOT / "results/compare_geospatial-local.json"
OUTPUT = ROOT / "results/compare-geospatial.png"
ENGINES = [("geox", "GeoX", "#146c94"), ("python", "Python + H3 C", "#657885"),
           ("duckdb", "DuckDB + Python", "#ce5933")]
SIZES = (1008, 100800, 1008000)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--input", type=Path, default=DEFAULT)
    parser.add_argument("--output", type=Path, default=OUTPUT)
    parser.add_argument("--optimized", action="store_true", help="label the cached IR v5 measurement")
    args = parser.parse_args()
    report = json.loads(args.input.read_text())
    if report.get("ok") is not True or report.get("unattempted") != 0:
        raise ValueError("the comparison must have completed successfully")
    samples = defaultdict(list)
    for sample in report["samples"]:
        if sample.get("ok") is not True or type(sample.get("wall_ns")) is not int or sample["wall_ns"] <= 0:
            raise ValueError("every measured sample must be successful with a positive wall time")
        samples[(sample["counts"]["input"], sample["engine"])].append(sample["wall_ns"] / 1_000_000_000)
    wanted = {(size, engine) for size in SIZES for engine, _, _ in ENGINES}
    if set(samples) != wanted or any(len(values) != 6 for values in samples.values()):
        raise ValueError("expected six samples for each workload and engine")

    fig, axes = plt.subplots(1, 3, figsize=(13, 5.2), sharey=True)
    fig.suptitle("One geospatial workload: wall-time comparison", x=0.06, y=0.96,
                 ha="left", fontsize=18, fontweight="bold", color="#203044")
    fig.text(0.06, 0.89, "Repeated weather observations · six fresh-process runs per engine and size · warm files",
             fontsize=10, color="#526676")
    for ax, size in zip(axes, SIZES):
        for index, (engine, _, color) in enumerate(ENGINES):
            values = samples[(size, engine)]
            median = statistics.median(values)
            ax.barh(index, median, color=color, height=0.60)
            ax.errorbar(median, index, xerr=[[median - min(values)], [max(values) - median]],
                        color="#203044", capsize=3, linewidth=1, fmt="none")
            ax.text(max(values) * 1.05, index, f"{median:.3f} s", va="center", fontsize=9)
        ax.set_title(f"{size:,} rows", fontsize=12, pad=10, color="#203044")
        ax.set_xlim(0, max(max(samples[(size, engine)]) for engine, _, _ in ENGINES) * 1.55)
        ax.grid(axis="x", color="#dce4e9", linewidth=0.8)
        ax.set_axisbelow(True)
        ax.set_xlabel("Wall time (seconds)")
    axes[0].set_yticks(range(len(ENGINES)), [label for _, label, _ in ENGINES])
    axes[0].invert_yaxis()
    cache_note = ("All three reuse H3 results for repeated coordinates." if args.optimized
                  else "Baselines cache three H3 coordinates.")
    fig.text(0.06, 0.12, "Bars: median; whiskers: minimum–maximum. " + cache_note,
             fontsize=9, color="#526676")
    fig.text(0.06, 0.075, "Only GeoX enforces its sandbox and sealed snapshot; this is not a productivity study.",
             fontsize=9, color="#526676")
    build_note = "GeoX: experimental cached IR v5 build" if args.optimized else "GeoX baseline: a264201"
    fig.text(0.06, 0.035, "Weather data: Open-Meteo / ERA5 / Copernicus C3S, modified 2024 · " + build_note,
             fontsize=8.5, color="#526676")
    fig.subplots_adjust(left=0.16, right=0.98, top=0.78, bottom=0.25, wspace=0.30)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    fig.savefig(args.output, dpi=150, facecolor="white")
    plt.close(fig)
    print(f"Wrote {args.output}")


if __name__ == "__main__":
    main()
