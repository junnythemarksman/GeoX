"""Exercise the resource runner with synthetic procfs observations."""

from pathlib import Path
import runpy
import tempfile
import unittest

runner = runpy.run_path(str(Path(__file__).with_name("test-resource-limits.py")))


class RssSampling(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.proc = Path(directory.name)
        self.children = self.proc / "1/task/1/children"
        self.children.parent.mkdir(parents=True)
        (self.proc / "1/statm").write_text("8 0\n")
        self.sample = runner["rss_counters"]()

    def observe(self):
        runner["observe_rss"](1, self.sample, self.proc)

    def test_missing_children_is_distinct_from_zero_resident_pages(self):
        self.observe()
        self.assertIsNone(self.sample["sampled_rss_sum_kib"])
        self.assertEqual(self.sample["rss_samples"], 0)
        self.children.write_text("")
        self.observe()
        self.assertEqual(self.sample["sampled_rss_sum_kib"], 0)
        self.assertEqual(self.sample["rss_samples"], 1)

    def test_missing_child_statm_skips_the_entire_observation(self):
        self.children.write_text("2\n")
        (self.proc / "1/statm").write_text("8 3\n")
        (self.proc / "2").mkdir()
        child = self.proc / "2/statm"
        child.write_text("8 4\n")
        self.observe()
        child.unlink()
        (self.proc / "1/statm").write_text("8 8\n")
        self.observe()
        self.assertEqual(self.sample, dict(rss_samples=1, with_child=1,
                                           sampled_rss_sum_kib=7 * runner["PAGE_KIB"]))


if __name__ == "__main__":
    unittest.main()
