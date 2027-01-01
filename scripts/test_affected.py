"""Compare affected test selection with independent clean executions."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import affected

ALL = set(affected.CASES)
REAL = set(affected.REAL_CASES)
SPATIAL = set(affected.SPATIAL_CASES)
CELLS = "usgs-earthquakes/cells.geox"
DAILY = "usgs-earthquakes/daily.geox"
WEATHER = "weather-real/main.geox"
TRANSIT = "transit-real/main.geox"
AREA = "boundaries-real/main.geox"
MAP = "boundaries-real/map.geox"
JOIN = "join-real/main.geox"
PAIRS = "join-real/pairs.geox"
CLI = None


class Comparison(unittest.TestCase):
    options = {}

    def setUp(self):
        if CLI is None:
            self.skipTest("pass the matching built CLI to scripts/test_affected.py")
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.fixtures = self.root / "fixtures"
        self.session = affected.Session(CLI, self.fixtures, **self.options)
        source = affected.EXAMPLES if self.options else affected.FIXTURES
        for name, data in affected.snapshot(source, self.session.cases).items():
            path = self.fixtures / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)

    def compare(self, selected, reason=None, failures=()):
        actual = self.session.check()
        clean = affected.Session(self.session.cli, self.fixtures, cache=False, **self.options).check()
        for report in (actual, clean):
            self.assertEqual(set(report["cases"]), set(self.session.cases))
            self.assertEqual(report["ok"], not failures, report)
            self.assertEqual({k for k, v in report["cases"].items() if not v["ok"]},
                             set(failures), report)
        self.assertEqual({k for k, v in actual["cases"].items() if v["ran"]}, selected)
        for name, case in actual["cases"].items():
            self.assertEqual(case.get("error"), clean["cases"][name].get("error"))
            why = reason.get(name) if isinstance(reason, dict) else reason
            self.assertEqual(case["reasons"], [why] if name in selected else [], name)
            self.assertTrue(clean["cases"][name]["ran"])
            self.assertEqual(clean["cases"][name]["reasons"], ["disabled"])


class Affected(Comparison):
    def test_data_expected_failure_retry_and_repair(self):
        self.compare(ALL, "no_previous_pass")
        self.compare(set())
        data = self.fixtures / "pings.csv"
        info = data.stat()
        original = data.read_bytes()
        data.write_bytes(original.replace(b"40,45", b"40,91"))
        os.utime(data, ns=(info.st_atime_ns, info.st_mtime_ns))
        self.compare({data.name}, data.name, {data.name})
        self.compare({data.name}, "no_previous_pass", {data.name})
        data.write_bytes(original)
        self.compare({data.name}, "no_previous_pass")
        expected = self.fixtures / "multi-cell.expected.json"
        expected.write_text("[]")
        multi = {"multi-cell.csv", "multi-cell.parquet"}
        self.compare(multi, expected.name, multi)

    def test_shared_source_schema_policy_and_missing_fixture(self):
        self.compare(ALL, "no_previous_pass")
        source = self.fixtures / "main.geox"
        source.write_bytes(b"# comment\n" + source.read_bytes())
        self.compare(ALL, source.name)
        manifest = self.fixtures / "geox.toml"
        original = manifest.read_bytes()
        manifest.write_bytes(original.replace(b"lon =", b"lng ="))
        self.compare(ALL, manifest.name, ALL)
        manifest.write_bytes(original)
        self.compare(ALL, "no_previous_pass")
        manifest.write_bytes(original.replace(b'read_roots = ["."]', b'read_roots = ["other"]'))
        self.compare(ALL, manifest.name, ALL)
        manifest.write_bytes(original)
        self.compare(ALL, "no_previous_pass")
        manifest.rename(self.root / manifest.name)
        manifest.symlink_to(self.root / manifest.name)
        with self.assertRaises(ValueError):
            self.session.check()
        manifest.unlink()
        with self.assertRaises(ValueError):
            self.session.check()
        (self.root / manifest.name).rename(manifest)
        self.compare(ALL, "no_previous_pass")

    def test_binary_modes_unresolved_libraries_and_changed_pins(self):
        self.session.cli = self.root / "geox"
        shutil.copy2(CLI, self.session.cli)
        worker = self.root / "geox-worker"
        shutil.copy2(CLI.with_name(worker.name), worker)
        self.compare(ALL, "no_previous_pass")
        worker.chmod(worker.stat().st_mode ^ 0o0001)
        self.compare(ALL, "worker")
        # Failure to identify the runtime always causes a clean run. The
        # failure also invalidates the previous selection for the next round.
        with patch.object(affected, "LOADER", self.root / "absent"):
            self.compare(ALL, "unknown_build")
        self.compare(ALL, "no_previous_pass")
        for name in ("Cargo.lock", "rust-toolchain.toml", "scripts/setup-duckdb.sh"):
            (self.root / name).parent.mkdir(exist_ok=True)
            shutil.copy2(affected.ROOT / name, self.root / name)
        with patch.object(affected, "ROOT", self.root):
            self.compare(ALL, "pins")
            lock = self.root / "Cargo.lock"
            lock.write_bytes(lock.read_bytes() + b"\n")
            self.compare(ALL, "pins")
            lock.unlink()
            lock.symlink_to(lock)
            self.compare(ALL, "unknown_build")
        self.compare(ALL, "no_previous_pass")

    def test_unsupported_and_malformed_manifest_repair(self):
        self.compare(ALL, "no_previous_pass")
        manifest = self.fixtures / "geox.toml"
        original = manifest.read_bytes()
        for field in (br"\u0050olygon<OGC:CRS84>", b"FutureType"):
            manifest.write_bytes(original.replace(b"Float64?", field))
            self.compare(ALL, "outside_first_run", ALL)
        manifest.write_bytes(b"nested = " + b"[" * 2000 + b"]" * 2000)
        self.compare(ALL, "outside_first_run", ALL)
        manifest.write_bytes(original)
        self.compare(ALL, "no_previous_pass")
        source = self.fixtures / "main.geox"
        source.write_bytes(b"# spatial_join\n" + source.read_bytes())
        self.compare(ALL, "outside_first_run")
        self.compare(ALL, "outside_first_run")
        shutil.copy2(affected.FIXTURES / source.name, source)
        self.compare(ALL, "no_previous_pass")

    def test_watch_cli_symlink_loop(self):
        loop = self.root / "geox"
        loop.symlink_to(loop)
        proc = subprocess.run([sys.executable, affected.__file__, loop, "--watch"],
                              capture_output=True, input=b"\n", timeout=10)
        self.assertEqual(proc.returncode, 1)
        self.assertEqual(proc.stderr, b"")
        first, second = map(json.loads, proc.stdout.splitlines())
        for report in (first, second):
            self.assertFalse(report["ok"])
            self.assertIn("error", report)

    def test_preview_report_contract(self):
        files = affected.snapshot(self.fixtures)
        real = subprocess.run([CLI, "preview", "main.geox", "--limit", "2", "--json"],
                              cwd=self.fixtures, env={}, capture_output=True, check=True, timeout=30)
        for key, value in (("schema_version", True), ("version", 1), ("sampling", "input"),
                           ("requested_limit", 1), ("effective_limit", 1), ("returned", True),
                           ("extra", float("nan"))):
            with self.subTest(key=key):
                report = json.loads(real.stdout)
                section = report if key == "schema_version" else report["preview"]
                section[key] = value
                broken = subprocess.CompletedProcess(real.args, 0, json.dumps(report), b"")
                with patch.object(subprocess, "run", return_value=broken):
                    with self.assertRaises(ValueError):
                        affected.exercise(CLI, files, "pings.csv", affected.CASES["pings.csv"])

    def test_watch_rounds_and_exit(self):
        proc = subprocess.run([sys.executable, affected.__file__, CLI, "--watch"],
                              capture_output=True, input=b"\n", timeout=60, check=True)
        first, second = map(json.loads, proc.stdout.splitlines())
        self.assertTrue(all(v["ran"] for v in first["cases"].values()))
        self.assertFalse(any(v["ran"] for v in second["cases"].values()))


class RealExamples(Comparison):
    options = {"real": True}

    def test_shared_data_source_expectations_and_no_overwrite(self):
        self.assertEqual(REAL, {CELLS, DAILY, WEATHER})
        previous = self.fixtures / "weather-real/out/result.json"
        previous.parent.mkdir()
        previous.write_bytes(b"existing user data")
        inode = previous.stat().st_ino
        self.compare(REAL, "no_previous_pass")
        self.compare(set())
        source = self.fixtures / DAILY
        source.write_bytes(b"# edited\n" + source.read_bytes())
        self.compare({DAILY}, DAILY)

        # Same size and timestamp. Both use the input, but only one uses latitude.
        name = "usgs-earthquakes/earthquakes.csv"
        data = self.fixtures / name
        original, info = data.read_bytes(), data.stat()
        data.write_bytes(original.replace(b"37.4933", b"97.4933", 1))
        os.utime(data, ns=(info.st_atime_ns, info.st_mtime_ns))
        self.compare({CELLS, DAILY}, name, {CELLS})
        self.compare({CELLS}, "no_previous_pass", {CELLS})
        data.write_bytes(original)
        self.compare({CELLS, DAILY}, {CELLS: "no_previous_pass", DAILY: name})

        name = "weather-real/expected.json"
        expected = self.fixtures / name
        original = expected.read_bytes()
        expected.write_bytes(original.replace(b'"hot_samples":11', b'"hot_samples":11.0', 1))
        self.compare({WEATHER}, name, {WEATHER})
        expected.write_bytes(original)
        self.compare({WEATHER}, "no_previous_pass")
        self.assertEqual((previous.stat().st_ino, previous.read_bytes()), (inode, b"existing user data"))

    def test_manifest_policy_binding_and_unknown_build(self):
        self.compare(REAL, "no_previous_pass")
        name = "usgs-earthquakes/geox.toml"
        manifest = self.fixtures / name
        original = manifest.read_bytes()
        manifest.write_bytes(original.replace(b'write_roots = ["out"]', b'write_roots = ["other"]'))
        self.compare({CELLS, DAILY}, name, {CELLS, DAILY})
        for changed in (original.replace(b"earthquakes.csv", b"other.csv"),
                        original.replace(b"Float64", br"\u0050olygon<OGC:CRS84>"),
                        b"[datasets"):
            manifest.write_bytes(changed)
            self.compare({CELLS, DAILY}, "no_previous_pass", {CELLS, DAILY})
        manifest.write_bytes(original)
        self.compare({CELLS, DAILY}, "no_previous_pass")
        with patch.object(affected, "LOADER", self.root / "absent"):
            self.compare(REAL, "unknown_build")
        self.compare(REAL, "no_previous_pass")
        # The running Python code cannot be refreshed by changing a cache key.
        edited = self.root / "affected.py"
        edited.write_bytes(Path(affected.__file__).read_bytes() + b"\n")
        with patch.object(affected, "__file__", str(edited)):
            with self.assertRaisesRegex(ValueError, "restart"):
                self.session.check()
        self.assertFalse(self.session.passed)

    def test_missing_and_invalid_inputs_clear_previous_passes(self):
        self.compare(REAL, "no_previous_pass")
        source = self.fixtures / WEATHER
        moved = self.root / source.name
        source.rename(moved)
        clean = affected.Session(CLI, self.fixtures, cache=False, real=True)
        for invalid in ("missing", "link", "fifo", "oversize"):
            with self.subTest(invalid=invalid):
                if invalid == "link":
                    source.symlink_to(moved)
                elif invalid == "fifo":
                    os.mkfifo(source)
                elif invalid == "oversize":
                    source.write_bytes(b" " * (1024 * 1024 + 1))
                for session in (self.session, clean):
                    with self.assertRaisesRegex(ValueError, WEATHER):
                        session.check()
                    self.assertFalse(session.passed)
                source.unlink(missing_ok=True)
        moved.rename(source)
        self.compare(REAL, "no_previous_pass")


class SpatialExamples(Comparison):
    options = {"spatial": True}

    def test_both_join_inputs_same_size_and_mtime(self):
        self.assertEqual(SPATIAL, {TRANSIT, AREA, MAP, JOIN, PAIRS})
        self.compare(SPATIAL, "no_previous_pass")
        self.compare(set())
        joins = {JOIN, PAIRS}
        # A changed place name preserves state totals. A changed state
        # label invalidates the expected rows of both queries.
        for name, old, new, failed in (
            ("join-real/places.csv", b"Aberdeen", b"AberdeEn", {PAIRS}),
            ("join-real/states.csv", b"California", b"CalifOrnia", joins),
        ):
            with self.subTest(name=name):
                path = self.fixtures / name
                original, info = path.read_bytes(), path.stat()
                path.write_bytes(original.replace(old, new, 1))
                os.utime(path, ns=(info.st_atime_ns, info.st_mtime_ns))
                self.compare(joins, name, failed)
                self.compare(failed, "no_previous_pass", failed)
                path.write_bytes(original)
                self.compare(joins, {k: "no_previous_pass" if k in failed else name for k in joins})

    def test_unordered_multisets_and_ordered_pairs(self):
        self.compare(SPATIAL, "no_previous_pass")
        for query in (TRANSIT, AREA, PAIRS):
            with self.subTest(query=query):
                name = str(Path(query).with_name(affected.SPATIAL_CASES[query].expected))
                path = self.fixtures / name
                rows = json.loads(path.read_bytes())
                path.write_text(json.dumps(rows[::-1]))
                selected = {AREA, MAP} if query == AREA else {query}
                if query == PAIRS:
                    self.compare(selected, name, selected)
                else:
                    self.compare(selected, name)
                    path.write_text(json.dumps([rows[1], *rows[1:]]))
                    self.compare(selected, name, selected)
                path.write_text(json.dumps(rows))
                self.compare(selected, "no_previous_pass")

    def test_map_source_only_failure_retry_and_repair(self):
        self.compare(SPATIAL, "no_previous_pass")
        source = self.fixtures / MAP
        original = source.read_bytes()
        source.write_bytes(original.replace(b"area_m2", b"area_k2"))
        self.compare({MAP}, MAP, {MAP})
        self.compare({MAP}, "no_previous_pass", {MAP})
        source.write_bytes(original)
        self.compare({MAP}, "no_previous_pass")
        self.compare(set())

    def test_geojson_coordinate_order_and_independent_map_reference(self):
        files = affected.snapshot(self.fixtures, affected.SPATIAL_CASES)
        original = affected.invoke

        def swap_axes(cli, project, action, *args, **kwargs):
            report = original(cli, project, action, *args, **kwargs)
            if action == "preview" and mutation == "preview":
                report["preview"]["rows"][0]["shape"]["coordinates"][0][0][0].reverse()
            if action == "run" and report["ok"] and args[-1].endswith(".geojson"):
                if mutation == "schema":
                    fields = report["run"]["output"]["schema"]
                    next(f["geometry"] for f in fields if "geometry" in f)["axes"].reverse()
                    return report
                # Keep the file and manifest consistent to isolate the row check.
                path = project / args[-1]
                collection = json.loads(path.read_bytes())
                geometry = collection["features"][0]["geometry"]
                coords = geometry["coordinates"]
                if geometry["type"] == "MultiPolygon":
                    coords = coords[0][0][0]
                coords.reverse()
                data = json.dumps(collection).encode()
                path.write_bytes(data)
                report["run"]["output"].update(bytes=len(data), hash=affected.digest(data))
            return report

        for query, mutation, error in ((MAP, "preview", "state coordinates differ"),
                                       (MAP, "file", "published rows"),
                                       (TRANSIT, "file", "published rows"),
                                       (TRANSIT, "schema", "published schema")):
            with self.subTest(query=query, mutation=mutation):
                with patch.object(affected, "invoke", side_effect=swap_axes):
                    with self.assertRaisesRegex(ValueError, error):
                        affected.exercise_example(CLI, files, query, affected.SPATIAL_CASES[query])

    def test_geos_dependencies_and_corrupt_parquet(self):
        self.compare(SPATIAL, "no_previous_pass")
        required = {AREA, MAP, JOIN, PAIRS}
        # Change the identified path without changing the installed runtime.
        alias = self.root / "geos"
        alias.symlink_to(affected.GEOS_C)
        with patch.object(affected, "GEOS_C", alias):
            self.compare(required, "geos")
            self.compare(set())
            alias.unlink()
            self.compare(required, "unknown_geos")
            self.compare(required, "unknown_geos")
        self.compare(required, "no_previous_pass")
        # The loader is also in the dependency list. A link to it must
        # not be mistaken for a match with the GEOS core library.
        core = self.root / affected.GEOS_CORE.name
        core.symlink_to(affected.LOADER)
        with patch.object(affected, "GEOS_CORE", core):
            self.compare(required, "unknown_geos")
        self.compare(required, "no_previous_pass")
        name = "boundaries-real/states.parquet"
        path = self.fixtures / name
        original = path.read_bytes()
        path.write_bytes(original[:-4] + b"XXXX")
        self.compare({AREA, MAP}, name, {AREA, MAP})
        path.write_bytes(original)
        self.compare({AREA, MAP}, "no_previous_pass")

    def test_join_binding_and_report_integrity(self):
        self.compare(SPATIAL, "no_previous_pass")
        name = "join-real/geox.toml"
        path = self.fixtures / name
        path.write_bytes(path.read_bytes().replace(b"states.csv", b"places.csv"))
        self.compare({JOIN, PAIRS}, name, {JOIN, PAIRS})
        files = affected.snapshot(affected.EXAMPLES, affected.SPATIAL_CASES)
        original = affected.invoke
        for command, field, value, expected in (
            ("check", "output", [], "checked output schema"),
            ("plan", "ir.ir_version", 5.0, "plan version"),
            ("plan", "requested_policy.granted", True, "policy"),
            ("plan", "ir.nodes.0.output.0.nullable", 0, "scan schema"),
            ("plan", "ir.nodes.2.zones_3857.schema.0.name", "coordinates", "join schema"),
            ("preview", "join_inputs.right.hash", "wrong input", "snapshots differ"),
            ("run", "join_inputs.left.hash", "wrong input", "snapshots differ"),
            ("run", "plan.semantic_hash", "wrong plan", "identity differs"),
            ("run", "plan.operations", ["scan"], "identity differs"),
            ("run", "version", 3, "identity differs"),
            ("run", "input.schema", [], "published schema"),
            ("run", "input.bytes", 1, "identity differs"),
            ("run", "input.hash_basis", "original_file", "identity differs"),
            ("run", "output.bytes", 1, "identity differs"),
            ("run", "versions.geos", "unknown", "unexpected GEOS"),
        ):
            def corrupt(cli, project, action, *args, **kwargs):
                report = original(cli, project, action, *args, **kwargs)
                if action == command and report["ok"]:
                    target = report[action]
                    *sections, key = field.split(".")
                    for part in sections:
                        target = target[int(part) if isinstance(target, list) else part]
                    target[key] = value
                return report

            with self.subTest(command=command, field=field):
                with patch.object(affected, "invoke", side_effect=corrupt):
                    with self.assertRaisesRegex(ValueError, expected):
                        affected.exercise_example(CLI, files, JOIN, affected.SPATIAL_CASES[JOIN])


if __name__ == "__main__":
    CLI = Path(sys.argv.pop(1)).resolve(strict=True)
    unittest.main()
