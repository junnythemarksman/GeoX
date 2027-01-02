from pathlib import Path
import unittest
from unittest.mock import patch

import review_codex_v3_evidence as reviewer


class EvidenceReviewTests(unittest.TestCase):
    def test_receipt_commitment_mismatch_fails_before_loading_evidence(self):
        with patch.object(reviewer.trial, "verified", return_value={"schedule": {}}), \
                patch.object(reviewer.broker, "file_hash", return_value="actual"), \
                patch.object(reviewer.broker, "load") as load:
            with self.assertRaises(ValueError):
                reviewer.review(Path("/private/trial"), Path("/private/prior"), {},
                                "trial", "expected", Path("/private/report"))
            load.assert_not_called()

    def test_incomplete_receipt_set_fails_closed(self):
        with patch.object(reviewer.trial, "verified", return_value={"schedule": {"one": [0, 0, "baseline"]}}), \
                patch.object(reviewer.broker, "file_hash", return_value="expected"), \
                patch.object(reviewer.broker, "load", return_value={"one": None}):
            with self.assertRaises(ValueError):
                reviewer.review(Path("/private/trial"), Path("/private/prior"), {},
                                "trial", "expected", Path("/private/report"))


if __name__ == "__main__":
    unittest.main()
