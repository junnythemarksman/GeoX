"""Run with python3 -B benchmarks/test_weather.py /path/to/geox."""

from collections import Counter
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

# Keep the adjacent harness importable under Python's safe-path mode.
sys.path.insert(0, str(Path(__file__).resolve().parent))
import weather

CLI = Path("target/debug/geox")


class WeatherBenchmarkTests(unittest.TestCase):
    def test_repeats_exact_rows_with_one_header(self):
        header, *rows = (weather.EXAMPLE / "weather.csv").read_bytes().splitlines(True)
        with tempfile.TemporaryDirectory() as directory:
            project = Path(directory)
            with self.assertRaises(ValueError):
                weather.generate(project, 2001)
            size = weather.generate(project, 2)
            data = project / "weather.csv"
            self.assertEqual(size, data.stat().st_size)
            self.assertEqual(weather.digest(data),
                             "sha256:93716d600ee5c54991bbb4e1896bd1b4859d9d213a1460c270135cf25da6c249")
            first, *repeated = data.read_bytes().splitlines(True)
            self.assertEqual(header, first)
            self.assertEqual(Counter(repeated), Counter(rows * 2))
            self.assertNotEqual(repeated[:504], repeated[504:])

    def test_reference_and_real_pair(self):
        rows, _ = weather.expected(weather.reference(), 1)
        self.assertEqual(rows, json.loads((weather.EXAMPLE / "expected.json").read_bytes()))
        report = weather.benchmark(CLI, [2], 2)
        self.assertTrue(report["ok"], report)
        self.assertEqual(report["passed"], 2)
        for sample in report["samples"]:
            self.assertEqual(sample["counts"]["input"], 1008)
            self.assertEqual(sample["counts"]["processed"], 342)
            self.assertEqual(sample["policy"]["max_input_bytes"], sample["input_bytes"])
            self.assertGreater(sample["max_process_rss_kib"], 0)
            self.assertGreater(sample["wall_ns"], 0)

    def test_wait4_reports_largest_process_including_reaped_child(self):
        # Read both per-process high-water marks from a separate wrapper.
        code = """
import resource, subprocess, sys
subprocess.run([sys.executable, "-c", "data = bytearray(32 << 20)"], check=True)
print(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss,
      resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss)
"""
        sample = {}
        output = weather.measure([sys.executable, "-c", code], Path.cwd(), sample, {})
        wrapper, child = map(int, output.split())
        self.assertGreater(child, wrapper)
        self.assertEqual(sample["max_process_rss_kib"], child)

    def test_timeouts_are_distinct(self):
        with patch.object(weather, "COMMAND_TIMEOUT_S", 0.02):
            with self.assertRaisesRegex(weather.Failure, "command_timeout"):
                weather.measure([sys.executable, "-c", "import time; time.sleep(5)"], Path.cwd(), {}, {})
        with patch.object(weather, "measure", return_value=b'{"diagnostics":[{"code":"GX-RUN-004"}]}'):
            with self.assertRaisesRegex(weather.Failure, "worker_timeout"):
                weather.measured_run(CLI, Path.cwd(), {"exit_code": 3})

    def test_corruption_stops_at_first_failed_sample(self):
        measured = weather.measured_run

        def corrupt(cli, project, sample):
            result = measured(cli, project, sample)
            run = result["run"]
            if problem == "counts":
                result["counts"]["invalid"] = False
            elif problem == "policy":
                run["policy"]["network"] = True
            elif problem == "provenance":
                run["input"]["hash"] = "private"
            else:
                path = project / "out/result.json"
                rows = json.loads(path.read_bytes())
                rows[0]["hot_samples"] = float(rows[0]["hot_samples"])
                path.write_text(json.dumps(rows))
            return result

        for problem in ("counts", "policy", "provenance", "records"):
            with self.subTest(problem=problem), patch.object(weather, "measured_run", corrupt):
                report = weather.benchmark(CLI, [2, 200], 2)
                self.assertFalse(report["ok"])
                self.assertEqual((report["passed"], report["failed"], report["unattempted"]), (0, 1, 3))
                self.assertEqual(report["samples"][0]["error"], problem)
                self.assertNotIn("private", json.dumps(report))


if __name__ == "__main__":
    if len(sys.argv) > 1:
        CLI = Path(sys.argv.pop(1))
    unittest.main()
