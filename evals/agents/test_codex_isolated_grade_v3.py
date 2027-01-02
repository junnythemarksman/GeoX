from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import codex_isolated_grade_v3 as grader
import tool_capture_v3 as broker


class IsolatedReplayTests(unittest.TestCase):
    def test_rejects_changed_receipt_manifest_before_launch(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            broker.frozen(root / "receipts.json", {"key": None})
            with patch.object(grader.subprocess, "run") as launch:
                with self.assertRaises(ValueError):
                    grader.replay(root, {"schedule": {"key": [0, 0, "baseline"]}}, {},
                                  "0" * 64, root / "work")
                launch.assert_not_called()

    def test_rejects_missing_or_extra_schedule_keys(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            manifest = root / "receipts.json"
            broker.frozen(manifest, {"unexpected": None})
            with patch.object(grader.subprocess, "run") as launch:
                with self.assertRaises(ValueError):
                    grader.replay(root, {"schedule": {"key": [0, 0, "baseline"]}}, {},
                                  broker.file_hash(manifest), root / "work")
                launch.assert_not_called()


if __name__ == "__main__":
    unittest.main()
