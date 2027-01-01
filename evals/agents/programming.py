"""Compare fixed programming mistakes on the public executable tasks, offline."""

import argparse
import csv
import datetime as dt
import json
import platform
import subprocess
import tempfile
from collections import Counter
from pathlib import Path

import h3
import pyproj
import shapely

import controls
import corpus
import score
import trial

SEED = bytes(32)
# Each edit starts from the passing control. Keep these paired with the branches below.
EDITS = {
    "regions": {
        "direct_coarse": ("h3_parent(index, resolution: 1)",
                          "h3(point(lon: east, lat: north), resolution: 1)"),
        "finer_parent": ("resolution: 1", "resolution: 3"),
        "missing_lat_guard": (" and is_present(north)", ""),
        "drop_negative": ("|> derive index", "|> filter east >= 0.0 and north >= 0.0\n|> derive index"),
    },
    "strict": {
        "swap_xy": ("lon: x, lat: y", "lon: y, lat: x"),
        "bad_resolution": ("resolution: 2", "resolution: 16"),
        "wrong_resolution": ("resolution: 2", "resolution: 3"),
        "drop_antimeridian": ("|> select seq", "|> filter x < 180.0\n|> select seq"),
    },
    "lengths": {
        "exclusive": (">=", ">"),
        "scale": ("1250", "125"),
    },
    "blocks": {
        "wrong_width": ("hours: 7", "hours: 8"),
        "zero_width": ("hours: 7", "hours: 0"),
    },
    "zones": {
        "degrees_as_metres": ("web_mercator(point(lon: longitude, lat: latitude))",
                              "point(lon: longitude, lat: latitude)"),
        "exclude_edge": ("covers(zones_3857(districts), p)", "within(p, zones_3857(districts))"),
        "swap_axes": ("lon: longitude, lat: latitude", "lon: latitude, lat: longitude"),
    },
}


def read(path):
    with path.open(encoding="utf-8", newline="") as stream:
        return list(csv.DictReader(stream))


class CoordinateError(ValueError):
    pass


def cell(x, y, resolution):
    if x is None or y is None or not (-180 <= x <= 180 and -90 <= y <= 90):
        raise CoordinateError
    return h3.latlng_to_cell(y, x, resolution)


def python_rows(project, task, edit):
    rows = read(project / "input.csv")
    if task == "regions":
        counts = Counter()
        for row in rows:
            if not row["east"] or (edit != "missing_lat_guard" and not row["north"]):
                continue
            x = float(row["east"])
            y = float(row["north"]) if row["north"] else None
            if edit == "drop_negative" and (x < 0 or y < 0):
                continue
            index = cell(x, y, 2)
            parent = (cell(x, y, 1) if edit == "direct_coarse"
                      else h3.cell_to_parent(index, 3 if edit == "finer_parent" else 1))
            counts[parent] += 1
        return [dict(parent=p, visits=n) for p, n in sorted(counts.items())]

    if task == "strict":
        resolution = {"bad_resolution": 16, "wrong_resolution": 3}.get(edit, 2)
        result = []
        for row in rows:
            x, y = float(row["x"]), float(row["y"])
            if edit == "swap_xy":
                x, y = y, x
            index = cell(x, y, resolution)
            if edit != "drop_antimeridian" or x < 180:
                result.append(dict(seq=int(row["seq"]), cell=index))
        return result

    if task == "lengths":
        minimum = 125 if edit == "scale" else 1250
        result = []
        for row in rows:
            distance = int(row["distance"])
            if distance > minimum or (edit != "exclusive" and distance == minimum):
                result.append(dict(route=int(row["route"]), distance=distance))
        return result

    if task == "blocks":
        epoch = dt.datetime(1970, 1, 1, tzinfo=dt.UTC)
        width = dt.timedelta(hours={"wrong_width": 8, "zero_width": 0}.get(edit, 7))
        counts = Counter()
        for row in rows:
            offset = dt.datetime.fromisoformat(row["instant"]) - epoch
            start = epoch + (offset // width) * width
            counts[start.isoformat(timespec="milliseconds").replace("+00:00", "Z")] += 1
        return [dict(block=t, arrivals=n) for t, n in sorted(counts.items())]

    if task == "zones":
        project_point = pyproj.Transformer.from_crs("OGC:CRS84", 3857, always_xy=True)
        zones = [(row["label"], shapely.Polygon(json.loads(row["coordinates"])[0]))
                 for row in read(project / "districts.csv")]
        counts = Counter()
        for row in rows:
            x, y = float(row["longitude"]), float(row["latitude"])
            if edit == "swap_axes":
                x, y = y, x
            if edit != "degrees_as_metres":
                x, y = project_point.transform(x, y, errcheck=True)
            point = shapely.Point(x, y)
            for label, polygon in zones:
                match = point.within(polygon) if edit == "exclude_edge" else polygon.covers(point)
                if match:
                    counts[label] += 1
        return [dict(district=d, sightings=n) for d, n in counts.items()]
    raise ValueError(task)


def python_cases(task, edit):
    def canonical(rows):
        values = [json.dumps(row, sort_keys=True) for row in rows]
        return values if task in corpus.ORDERED else sorted(values)

    outcomes = []
    with tempfile.TemporaryDirectory() as directory:
        project = Path(directory)
        for expected in corpus.prepare(project, task, SEED):
            try:
                rows = python_rows(project, task, edit)
            except CoordinateError:
                outcome = "pass" if expected is None else "rejected"
            except (h3.H3ResDomainError, h3.H3ResMismatchError, ZeroDivisionError):
                outcome = "rejected"
            else:
                outcome = ("pass" if expected is not None and canonical(rows) == canonical(expected)
                           else "silent_wrong")
            outcomes.append(outcome)
    return outcomes


def geox_cases(cli, task, edit):
    source = controls.CONTROLS[task][-1]
    if edit:
        old, new = EDITS[task][edit]
        if source.count(old) != 1:
            raise ValueError(f"stale edit {task}/{edit}")
        source = source.replace(old, new)
    with tempfile.TemporaryDirectory() as directory:
        project = Path(directory)
        (project / "geox.toml").write_text(corpus.manifest(corpus.TASKS[task]))
        (project / "answer.geox").write_text(source)
        check = subprocess.run([cli, "check", "answer.geox", "--json"],
                               cwd=project, capture_output=True, timeout=20)
        reply = json.loads(check.stdout)
        errors = [d["code"] for d in reply["diagnostics"] if d["severity"] == "error"]
        if check.returncode and not (check.returncode == 2 and errors
                                     and set(errors) <= score.REJECTIONS[2]):
            raise RuntimeError("unexpected check failure")
        if reply["ok"] is not (check.returncode == 0) or bool(errors) != bool(check.returncode):
            raise RuntimeError("inconsistent check")
    outcomes = score.evaluate(cli, task, source, SEED)
    if errors and set(outcomes) != {"rejected"}:
        raise RuntimeError("check and preview disagree")
    return errors, outcomes


def classify(cases):
    if not cases or not set(cases) <= {"pass", "rejected", "silent_wrong"}:
        raise RuntimeError(f"inconclusive grading {cases}")
    if "silent_wrong" in cases:
        return "silent_wrong"
    return "rejected" if "rejected" in cases else "pass"


def benchmark(cli):
    summaries = {arm: Counter() for arm in ("geox", "python")}
    results = []
    for task, edits in EDITS.items():
        for edit in [None, *edits]:
            errors, gx = geox_cases(cli, task, edit)
            py = python_cases(task, edit)
            if len(gx) != len(py):
                raise RuntimeError("unpaired cases")
            for arm, cases in [("geox", gx), ("python", py)]:
                verdict = classify(cases)
                if edit is None:
                    if verdict != "pass":
                        raise RuntimeError(f"{task} {arm} control failed {cases}")
                else:
                    summaries[arm][verdict] += 1
            results.append(dict(task=task, edit=edit, geox_check_errors=errors, geox=gx, python=py))
    files = [cli, cli.with_name("geox-worker"), corpus.PROMPTS, corpus.VECTORS,
             *(Path(module.__file__) for module in (controls, corpus, trial, score)), Path(__file__)]
    return dict(
        version=1, kind="paired_scripted_edits", cases_sha256=trial.commitment(SEED),
        prompt_version=corpus.PUBLIC["version"], corpus_version=corpus.VERSION,
        sha256={f.name: score.digest(f) for f in files},
        versions=dict(python=platform.python_version(), h3=h3.versions(), pyproj=pyproj.__version__,
                      proj=pyproj.proj_version_str, shapely=shapely.__version__,
                      geos=shapely.geos_version_string,
                      geox=json.loads(subprocess.check_output([cli, "--version", "--json"]))["versions"]),
        controls_per_arm=len(EDITS), edits_per_arm=sum(map(len, EDITS.values())),
        geox_static_rejections=sum(bool(r["geox_check_errors"]) for r in results),
        edits=summaries, results=results,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("cli", type=Path)
    print(json.dumps(benchmark(parser.parse_args().cli.resolve()), indent=2))
