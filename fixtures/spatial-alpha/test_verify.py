import math
import unittest

import verify


class ConformanceTests(unittest.TestCase):
    def test_expected_cases(self):
        verify.axes(verify.load("axis"))
        verify.topology(verify.load("topology"))
        verify.contracts(verify.load("unsupported"))

    def test_first_unrepresentable_step_past_each_limit_fails(self):
        for inverse, limits in [(False, (180, verify.MAX_LAT)), (True, (verify.MAX_X, verify.MAX_Y))]:
            for axis, limit in enumerate(limits):
                for sign in [-1, 1]:
                    pair = [0, 0]
                    pair[axis] = sign * limit
                    verify.transform(pair, inverse)
                    pair[axis] = sign * math.nextafter(limit, math.inf)
                    with self.assertRaisesRegex(ValueError, "out of domain"):
                        verify.transform(pair, inverse)

    def test_nonfinite_coordinates_fail(self):
        for value in (math.nan, math.inf, -math.inf):
            for pair in ((0, value), (value, 0)):
                with self.assertRaises(ValueError):
                    verify.transform(pair)

    def test_swapped_axes_cannot_pass(self):
        data = verify.load("axis")
        data["cases"][1]["lon_lat"].reverse()
        with self.assertRaisesRegex(ValueError, "reference"):
            verify.axes(data)

    def test_hole_edge_and_multiple_matches_cannot_be_dropped(self):
        for name, predicate in [("hole_edge", "covers"), ("overlap", "within")]:
            data = verify.load("topology")
            next(p for p in data["points"] if p["id"] == name)[predicate].pop()
            with self.assertRaisesRegex(ValueError, name):
                verify.topology(data)

    def test_winding_does_not_change_location(self):
        data = verify.load("topology")
        for parts in data["zones"].values():
            for rings in parts:
                for ring in rings:
                    ring.reverse()
        verify.topology(data)

    def test_null_crs_has_no_default(self):
        source = {"source": "geoparquet-1.1"}
        self.assertEqual(verify.metadata(source), "OGC:CRS84")
        self.assertEqual(verify.metadata(dict(source, crs=None)), "unknown_crs")
        self.assertEqual(verify.metadata({"source": "wkb"}), "unknown_crs")


if __name__ == "__main__":
    unittest.main()
