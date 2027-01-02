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
                                           sampled_rss_sum_kib=7 * runner["PAGE_KIB"],
                                           pss_samples=0, pss_with_child=0, sampled_pss_sum_kib=None))

    def test_peak_sums_can_occur_on_opposite_sides_of_worker_exit(self):
        self.children.write_text("2\n")
        parent = self.proc / "1"
        child = self.proc / "2"
        child.mkdir()
        (parent / "statm").write_text("8 2\n")
        (child / "statm").write_text("8 6\n")
        (parent / "smaps_rollup").write_text("Pss: 3 kB\n")
        (child / "smaps_rollup").write_text("Pss: 4 kB\n")
        self.observe()

        # The CLI grows after reaping the worker. Only PSS reaches a new peak.
        self.children.write_text("")
        (parent / "statm").write_text("8 5\n")
        (parent / "smaps_rollup").write_text("Pss: 12 kB\n")
        self.observe()
        (parent / "statm").write_text("8 1\n")
        (parent / "smaps_rollup").write_text("Pss: 2 kB\n")
        self.observe()
        self.assertEqual(self.sample, dict(rss_samples=3, with_child=1,
                                           sampled_rss_sum_kib=8 * runner["PAGE_KIB"],
                                           pss_samples=3, pss_with_child=1, sampled_pss_sum_kib=12))

    def test_missing_parent_rollup_does_not_count_child_pss_or_lose_rss_peak(self):
        self.children.write_text("2\n")
        child = self.proc / "2"
        child.mkdir()
        (child / "statm").write_text("8 6\n")
        (child / "smaps_rollup").write_text("Pss: 16 kB\n")
        self.observe()
        self.assertIsNone(self.sample["sampled_pss_sum_kib"])

        (self.proc / "1/statm").write_text("8 1\n")
        (self.proc / "1/smaps_rollup").write_text("Pss: 2 kB\n")
        (child / "statm").write_text("8 3\n")
        (child / "smaps_rollup").write_text("Pss: 6 kB\n")
        self.observe()
        self.assertEqual(self.sample, dict(rss_samples=2, with_child=2,
                                           sampled_rss_sum_kib=6 * runner["PAGE_KIB"],
                                           pss_samples=1, pss_with_child=1, sampled_pss_sum_kib=8))

    def test_rollups_require_all_processes_and_keep_rss_independent(self):
        self.children.write_text("2\n")
        (self.proc / "1/smaps_rollup").write_text("Pss:  0 kB\n")
        (self.proc / "2").mkdir()
        (self.proc / "2/statm").write_text("8 4\n")
        child = self.proc / "2/smaps_rollup"
        malformed = ["", "Pss_Dirty: 7 kB\n", "Pss: 3\n", "Pss: 4 MB\n",
                     "Pss:bad 5 kB\n", "Pss: -7 kB\n", "Pss: 6 kB\nPss: 7 kB\n"]
        for content in malformed:
            with self.subTest(content=content):
                child.write_text(content)
                self.observe()
                self.assertIsNone(self.sample["sampled_pss_sum_kib"])
        child.write_text("Pss: 0 kB\n")
        self.observe()
        self.assertEqual(self.sample["sampled_pss_sum_kib"], 0)
        (self.proc / "1/smaps_rollup").write_text("Rss: 99 kB\nPss: 3 kB\nPss_Dirty: 1 kB\n")
        child.write_text("Pss:  4 kB\n")
        self.observe()
        child.unlink()
        self.observe()
        self.assertEqual(self.sample["sampled_pss_sum_kib"], 7)
        self.assertEqual(self.sample["pss_samples"], 2)
        self.assertEqual(self.sample["pss_with_child"], 2)
        self.assertEqual(self.sample["rss_samples"], len(malformed) + 3)

    def test_invalid_statm_skips_observation(self):
        self.children.write_text("")
        (self.proc / "1/smaps_rollup").write_text("Pss: 1 kB\n")
        for content in ["", "8", "8 -1", "8 +1", "8 1_0", "bad 1"]:
            with self.subTest(content=content):
                (self.proc / "1/statm").write_text(content)
                self.observe()
                self.assertEqual(self.sample, runner["rss_counters"]())

    def test_invalid_process_list_skips_observation(self):
        # Every listed path resolves to a readable statm, so missing files
        # cannot mask a failure to reject an invalid process list.
        for name in [".", "0", "02", "2", "+2"]:
            (self.proc / name).mkdir(exist_ok=True)
            (self.proc / name / "statm").write_text("8 4\n")
        for content in ["1", "2 2", "2/", "2 .", "2 +2", "0", "02"]:
            with self.subTest(content=content):
                self.children.write_text(content)
                self.observe()
                self.assertEqual(self.sample, runner["rss_counters"]())


if __name__ == "__main__":
    unittest.main()
