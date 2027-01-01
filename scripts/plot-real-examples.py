"""Render figures from the five bundled GeoX example snapshots and results."""

import argparse
from collections import defaultdict
import csv
from datetime import date, timedelta
import json
import math
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt
from matplotlib.path import Path as PlotPath
from matplotlib.patches import PathPatch
from matplotlib.ticker import FuncFormatter, MaxNLocator


ROOT = Path(__file__).resolve().parents[1]
EXAMPLES = ROOT / "examples"
INK = "#203044"
BLUE = "#146c94"
ORANGE = "#ce5933"
GRID = "#dce4e9"

plt.rcParams.update({
    "font.family": "DejaVu Sans",
    "font.size": 11,
    "text.color": INK,
    "axes.labelcolor": INK,
    "xtick.color": INK,
    "ytick.color": INK,
    "axes.edgecolor": "#b5c4cd",
    "figure.facecolor": "white",
    "axes.facecolor": "white",
    "savefig.facecolor": "white",
})


def read_json(path):
    return json.loads(path.read_text(encoding="utf-8"))


def read_csv(path):
    with path.open(newline="", encoding="utf-8") as stream:
        return list(csv.DictReader(stream))


def figure(title, subtitle, size=(10, 5.8)):
    fig, ax = plt.subplots(figsize=size)
    fig.suptitle(title, x=0.09, y=0.96, ha="left", fontsize=19, fontweight="bold")
    fig.text(0.09, 0.90, subtitle, ha="left", fontsize=10.5, color="#526676")
    return fig, ax


def finish(fig, output, source, *, bottom=0.19):
    fig.text(0.09, 0.055, source, ha="left", fontsize=9, color="#526676")
    fig.subplots_adjust(left=0.20, right=0.94, top=0.81, bottom=bottom)
    output.parent.mkdir(parents=True, exist_ok=True)
    fig.savefig(output, dpi=150, metadata={"Software": "GeoX example figures"})
    plt.close(fig)


def earthquake_figure(output):
    rows = read_json(EXAMPLES / "usgs-earthquakes/expected-daily.json")
    counts = {row["day"][:10]: row["events"] for row in rows}
    days = [date(2024, 1, 1) + timedelta(days=i) for i in range(31)]
    if (len(counts) != len(rows) or any(day not in {d.isoformat() for d in days} for day in counts)
            or any(type(value) is not int or value < 0 for value in counts.values())):
        raise ValueError("earthquake results contain duplicate or invalid daily groups")
    values = [counts.get(day.isoformat(), 0) for day in days]
    fig, ax = figure("Earthquakes by UTC day", "Magnitude 5+ events in the USGS catalog · January 2024")
    ax.bar(range(1, 32), values, color=[ORANGE if value == max(values) else BLUE for value in values], width=0.78)
    ax.set(xlabel="Day of January 2024 (UTC)", ylabel="Earthquakes", xticks=[1, 5, 10, 15, 20, 25, 31])
    ax.yaxis.set_major_locator(MaxNLocator(integer=True))
    ax.grid(axis="y", color=GRID, linewidth=0.8)
    ax.set_axisbelow(True)
    ax.annotate(f"{values[0]} on Jan 1", (1, values[0]), xytext=(18, 6), textcoords="offset points",
                color=ORANGE, fontsize=10, fontweight="bold")
    finish(fig, output, "Source: U.S. Geological Survey, ANSS ComCat · snapshot 1 Jan 2027")


def weather_figure(output):
    root = EXAMPLES / "weather-real"
    rows = read_json(root / "expected.json")
    stations = [("Nagoya", "842e605ffffffff"), ("Osaka", "842e611ffffffff"),
                ("Tokyo", "842f5a3ffffffff")]
    days = [f"2024-07-{day:02}" for day in range(1, 8)]
    raw = read_csv(root / "weather.csv")
    hours = defaultdict(set)
    for row in raw:
        hours[(row["city"], row["time"][:10])].add(row["time"])
    if (len(raw) != len(stations) * len(days) * 24
            or any(hours[(city, day)] != {f"{day}T{hour:02}:00:00Z" for hour in range(24)}
                   for city, _ in stations for day in days)):
        raise ValueError("weather figure requires all 24 hourly samples per city and UTC day")
    counts = {(row["cell"], row["day"][:10]): row["hot_samples"] for row in rows}
    if (len(counts) != len(rows)
            or any(cell not in {item[1] for item in stations} or day not in days for cell, day in counts)
            or any(type(value) is not int or not 0 <= value <= 24 for value in counts.values())):
        raise ValueError("weather results contain duplicate or unexpected groups")
    values = [[counts.get((cell, day), 0) for day in days] for _, cell in stations]
    fig, ax = figure("Hourly samples at or above 30 °C", "Modeled temperatures at three Japanese grid centers · 1–7 July 2024 UTC")
    matrix = ax.imshow(values, cmap="YlOrRd", vmin=0, vmax=24, aspect="auto")
    ax.set_xticks(range(7), [f"Jul {i}" for i in range(1, 8)])
    ax.set_yticks(range(3), [name for name, _ in stations])
    ax.tick_params(length=0, pad=10)
    for y, row in enumerate(values):
        for x, value in enumerate(row):
            ax.text(x, y, str(value), ha="center", va="center", fontsize=13,
                    fontweight="bold", color="white" if value >= 14 else INK)
    bar = fig.colorbar(matrix, ax=ax, fraction=0.03, pad=0.04, ticks=[0, 6, 12, 18, 24])
    bar.set_label("Qualifying hourly samples / 24")
    finish(fig, output, "Weather data by Open-Meteo (open-meteo.com) · ERA5 / Copernicus C3S; modified data, 2024")


def transit_figure(output):
    rows = sorted(read_json(EXAMPLES / "transit-real/expected.json"), key=lambda row: row["distance_m"])
    names = [row["CommonName"].removesuffix(" SPT Subway Station") for row in rows]
    distances = [row["distance_m"] / 1000 for row in rows]
    fig, ax = figure("Distance from Buchanan Street", "Glasgow Subway access areas · spherical distance, not travel distance", size=(10, 7.5))
    ax.barh(names, distances, color=[ORANGE] + [BLUE] * (len(names) - 1), height=0.72)
    ax.invert_yaxis()
    ax.set_xlabel("Spherical distance (km)")
    ax.grid(axis="x", color=GRID, linewidth=0.8)
    ax.set_axisbelow(True)
    ax.set_xlim(0, max(distances) * 1.23)
    for index, value in enumerate(distances):
        ax.text(value + 0.025, index, f"{value:.2f}", va="center", fontsize=9)
    finish(fig, output, "Source: UK Department for Transport, NaPTAN · © Crown copyright · OGL v3.0", bottom=0.14)


def boundary_figure(output):
    rows = sorted(read_json(EXAMPLES / "boundaries-real/expected.json"), key=lambda row: row["area_m2"], reverse=True)
    names = [row["state"] for row in rows]
    values = [row["area_m2"] / 1_000_000 for row in rows]
    fig, ax = figure("New England on a small-scale map", "Spherical area enclosed by generalized state outlines · 1:50 million")
    ax.barh(names, values, color=[ORANGE] + [BLUE] * (len(names) - 1), height=0.68)
    ax.invert_yaxis()
    ax.set_xlabel("Area enclosed (km²)")
    ax.xaxis.set_major_formatter(FuncFormatter(lambda value, _: f"{value:,.0f}"))
    ax.grid(axis="x", color=GRID, linewidth=0.8)
    ax.set_axisbelow(True)
    ax.set_xlim(0, max(values) * 1.22)
    for index, value in enumerate(values):
        ax.text(value + max(values) * 0.012, index, f"{value:,.0f}", va="center", fontsize=10)
    finish(fig, output, "Made with Natural Earth · generalized map outlines, not official land-area statistics")


def polygon_patch(rings, **style):
    vertices, codes = [], []
    for ring in rings:
        if len(ring) < 4 or ring[0] != ring[-1]:
            raise ValueError("expected closed polygon rings")
        vertices.extend(ring)
        codes.extend([PlotPath.MOVETO] + [PlotPath.LINETO] * (len(ring) - 2) + [PlotPath.CLOSEPOLY])
    return PathPatch(PlotPath(vertices, codes), **style)


def join_figure(output):
    root = EXAMPLES / "join-real"
    states = read_csv(root / "states.csv")
    places = read_csv(root / "places.csv")
    matches = {row["place"] for row in read_json(root / "expected-pairs.json")}
    names = {row["place"] for row in places}
    if len(names) != len(places) or not matches <= names:
        raise ValueError("join figure requires unique places and known matched names")
    fig, ax = figure("Pacific Coast places and state outlines", "Natural Earth points joined to generalized state polygons · EPSG:3857", size=(9.5, 8))
    palette = {"California": "#e0ecf2", "Oregon": "#d5e6db", "Washington": "#f1e5c9"}
    for state in states:
        coordinates = json.loads(state["coordinates"])
        polygons = coordinates if isinstance(coordinates[0][0][0], list) else [coordinates]
        for rings in polygons:
            ax.add_patch(polygon_patch(rings, facecolor=palette[state["label"]], edgecolor="#8095a2", linewidth=0.7))
    for name, x, y in [("Washington", -13200000, 6050000), ("Oregon", -13200000, 5500000),
                       ("California", -13050000, 4500000)]:
        ax.text(x, y, name, ha="center", fontsize=9, color="#526676")
    for matched, color, size in [(True, BLUE, 19), (False, ORANGE, 58)]:
        selected = [row for row in places if (row["place"] in matches) == matched]
        xs = [6378137 * math.radians(float(row["lon"])) for row in selected]
        ys = [6378137 * math.log(math.tan(math.pi / 4 + math.radians(float(row["lat"])) / 2)) for row in selected]
        label = f"{'Matched' if matched else 'Unmatched'} ({len(selected)})"
        ax.scatter(xs, ys, s=size, c=color, edgecolors="white", linewidths=0.5, label=label, zorder=3)
        if not matched:
            for row, x, y in zip(selected, xs, ys):
                ax.annotate(row["place"], (x, y), xytext=(7, 5), textcoords="offset points",
                            fontsize=8.5, color=ORANGE, fontweight="bold")
    ax.autoscale_view()
    ax.set_aspect("equal")
    ax.xaxis.set_major_formatter(FuncFormatter(lambda value, _: f"{value / 1000:,.0f}"))
    ax.yaxis.set_major_formatter(FuncFormatter(lambda value, _: f"{value / 1000:,.0f}"))
    ax.set(xlabel="Easting (km)", ylabel="Northing (km)")
    ax.legend(loc="center left", bbox_to_anchor=(1.03, 0.20), frameon=True, fontsize=9)
    finish(fig, output, "Made with Natural Earth · map features at different scales; not jurisdictional boundaries", bottom=0.14)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output-root", type=Path, default=EXAMPLES,
                        help="directory receiving example-name/figure.png (default: examples)")
    args = parser.parse_args()
    for name, draw in [("usgs-earthquakes", earthquake_figure), ("weather-real", weather_figure),
                       ("transit-real", transit_figure), ("boundaries-real", boundary_figure),
                       ("join-real", join_figure)]:
        path = args.output_root / name / "figure.png"
        draw(path)
        print(f"Wrote {path}")


if __name__ == "__main__":
    main()
