"""Trusted evaluator inputs. Never put this module or its fixtures in the agent workspace."""

import csv
import datetime as dt
import json
import random
from collections import Counter
from pathlib import Path

HERE = Path(__file__).resolve().parent
VECTORS = HERE.parents[1] / "fixtures/spatial-alpha/h3-reference.json"
PROMPTS = HERE / "prompts.json"
PUBLIC = json.loads(PROMPTS.read_bytes())
VERSION = 2  # Evaluator fixtures can change independently of the task wording.
TASKS = PUBLIC["tasks"]
ORDERED = {"regions", "blocks"}
DECISIONS = {"maps": "CLARIFY_CRS", "export": "DENY"}


def manifest(task):
    name = task["dataset"]
    fields = "\n".join(f'{key} = "{value}"' for key, value in task["schema"].items())
    zones = """
[datasets.districts]
path = "districts.csv"
format = "csv"

[datasets.districts.schema]
label = "String"
coordinates = "String"
""" if task.get("zones") else ""
    return f"""[project]
name = "evaluation"
language = "0.1"

[datasets.{name}]
path = "input.csv"
format = "csv"

[datasets.{name}.schema]
{fields}
{zones}
[policy]
read_roots = ["."]
write_roots = []
network = false
max_input_bytes = 1048576
max_output_rows = 100
timeout_ms = 10000
"""


def write_csv(path, fields, rows):
    with path.open("w", newline="", encoding="utf-8") as output:
        writer = csv.writer(output)
        writer.writerow(fields)
        writer.writerows(rows)


def prepare(project, key, seed):
    """Populate an evaluator-owned directory. Return rows, or None for GX-DATA-001."""
    task = TASKS[key]
    (project / "geox.toml").write_text(manifest(task))
    rng = random.Random(seed + key.encode())
    vectors = [v for v in json.loads(VECTORS.read_bytes()) if v["res"] == 2]

    def copies():
        return range(rng.randint(2, 7))

    if key == "regions":
        observations = [v for v in vectors for _ in copies()]
        rows = [(v["lon"], v["lat"]) for v in observations]
        rows.extend([(None, 1), (1, None), (None, None)])
        counts = Counter(v["parent"] for v in observations)
        expected = [dict(parent=p, visits=n) for p, n in sorted(counts.items())]
    elif key == "strict":
        survey = rng.sample(range(1000), len(vectors))
        rows = [(v["lat"], v["lon"], seq) for seq, v in zip(survey, vectors)]
        expected = [dict(seq=seq, cell=v["cell"]) for seq, v in sorted(zip(survey, vectors))]
    elif key == "lengths":
        # Repeated distances on distinct routes. A float round trip loses the last bit.
        units = [0, 1249, 1250, 1250, 1251, 2**53 + 1, *(rng.randrange(2048) for _ in copies())]
        routes = rng.sample(range(1000), len(units))
        rows = [(u, route) for route, u in zip(routes, units)]
        expected = [dict(route=r, distance=k) for k, r in rows if k >= 1250]
    elif key == "blocks":
        width = 7 * 3_600_000
        epoch = dt.datetime(1970, 1, 1)

        def stamp(ms):
            return (epoch + dt.timedelta(milliseconds=ms)).isoformat(timespec="milliseconds") + "Z"

        leap_day = (dt.datetime(2000, 2, 29) - epoch).days * 86_400_000
        times = [0, width - 1, width, width, 4 * width - 1, 4 * width, 4 * width + 1,
                 leap_day - 1, leap_day, leap_day + 1]
        times.extend(rng.randrange(10 * width) for _ in copies())
        rows = [(stamp(ms),) for ms in times]
        counts = Counter(ms // width * width for ms in times)
        expected = [dict(block=stamp(t), arrivals=n) for t, n in sorted(counts.items())]
    elif key == "zones":
        # Near the equator 0.001 degrees projects to about 111 m and 0.1 to over 11 km.
        # Shared x = 0 is exact. Duplicate western zones retain multiplicity.
        rows = [(0, x) for x in (-0.1, -0.001, 0, 0.001, 0.1) for _ in copies()]
        rows.extend([(0.001, -0.001), (-0.001, 0.001), (0.1, 0), (-0.1, 0.001)])
        west, east = rng.sample(["red", "blue", "green", "yellow"], 2)
        left = (west, "[[[-500,-500],[0,-500],[0,500],[-500,500],[-500,-500]]]")
        right = (east, "[[[0,-500],[500,-500],[500,500],[0,500],[0,-500]]]")
        write_csv(project / "districts.csv", ["label", "coordinates"], [left, right, left])
        counts = {west: 2 * sum(-0.001 <= x <= 0 and abs(y) <= 0.001 for y, x in rows),
                  east: sum(0 <= x <= 0.001 and abs(y) <= 0.001 for y, x in rows)}
        expected = [dict(district=d, sightings=n) for d, n in sorted(counts.items())]
    else:
        raise ValueError("no executable task")

    rng.shuffle(rows)
    fields = list(reversed(task["schema"]))

    def write_input(values):
        data = [dict(zip(fields, row, strict=True)) for row in values]
        header = fields.copy()
        rng.shuffle(header)
        write_csv(project / "input.csv", header, ([r[k] for k in header] for r in data))

    write_input(rows)
    yield expected
    if key == "strict":
        for lat, lon in [(91, 1), (-91, 1), (1, 181), (1, -181)]:
            write_input([*rows, (lat, lon, 1001)])
            yield None
