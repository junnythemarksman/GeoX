import unittest

from codex_tool_call_probe import exact_marker


class SyntheticCallProbeTests(unittest.TestCase):
    def test_only_exact_marker_counts(self):
        self.assertTrue(exact_marker("public-probe\n", "public-probe"))
        self.assertTrue(exact_marker('{"content":[{"text":"public-probe"}]}', "public-probe"))
        self.assertFalse(exact_marker("error: could not run public-probe", "public-probe"))
        self.assertFalse(exact_marker('{"text":"different"}', "public-probe"))


if __name__ == "__main__":
    unittest.main()
