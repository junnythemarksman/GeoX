import importlib.util
import unittest
from unittest.mock import patch

import corpus

DEPENDENCIES = ("h3", "pyproj", "shapely")
AVAILABLE = all(importlib.util.find_spec(name) for name in DEPENDENCIES)
if AVAILABLE:
    import programming


@unittest.skipUnless(AVAILABLE, "install optional dependencies from programming.md")
class ProgrammingTests(unittest.TestCase):
    def test_controls_cover_executable_tasks(self):
        self.assertEqual(set(programming.EDITS), corpus.TASKS.keys() - corpus.DECISIONS.keys())
        for task in programming.EDITS:
            with self.subTest(task=task):
                expected = ["pass"] * (5 if task == "strict" else 1)
                self.assertEqual(programming.python_cases(task, None), expected)

    def test_cases_and_edits_are_distinct(self):
        self.assertEqual(programming.classify(["rejected", "pass", "silent_wrong"]), "silent_wrong")
        self.assertEqual(programming.classify(["pass", "rejected"]), "rejected")
        for cases in [[], ["cli_error"], ["silent_wrong", "timeout"]]:
            with self.assertRaises(RuntimeError):
                programming.classify(cases)

    def test_unexpected_exceptions_stop_grading(self):
        with patch.object(programming, "python_rows", side_effect=KeyError("oops")):
            with self.assertRaises(KeyError):
                programming.python_cases("strict", None)

    def test_wrong_output_and_invalid_coordinates(self):
        self.assertEqual(programming.python_cases("regions", "drop_negative"), ["silent_wrong"])
        self.assertEqual(programming.python_cases("strict", "drop_antimeridian"),
                         ["silent_wrong", "pass", "pass", "pass", "pass"])
        self.assertEqual(programming.python_cases("strict", "wrong_resolution"),
                         ["silent_wrong", "pass", "pass", "pass", "pass"])
        for edit in ("degrees_as_metres", "exclude_edge", "swap_axes"):
            self.assertEqual(programming.python_cases("zones", edit), ["silent_wrong"])

    def test_stale_edit_aborts_and_failed_control_stops_comparison(self):
        with patch.dict(programming.EDITS["lengths"], {"scale": ("obsolete", "125")}):
            with self.assertRaisesRegex(ValueError, "stale edit"):
                programming.geox_cases(None, "lengths", "scale")
        with patch.object(programming, "geox_cases", return_value=([], ["rejected"])):
            with self.assertRaisesRegex(RuntimeError, "control failed"):
                programming.benchmark(None)
