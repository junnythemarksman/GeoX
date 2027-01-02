import unittest
from pathlib import Path
from unittest.mock import patch

import codex_guest_batch_v2 as batch_v2
import codex_guest_batch_v3 as batch_v3
import codex_guest_public as guest_public
import codex_public_pilot as local_public
import codex_transport_public_v4 as transport_public


class HistoricalCollectionTests(unittest.TestCase):
    def test_live_entrypoints_fail_before_launching_processes(self):
        attempts = [
            lambda: batch_v2.run(Path("/unused"), {}, "", "", "", False),
            lambda: batch_v3.run(Path("/unused"), {}, "", "", "", False),
            lambda: guest_public.run(Path("/unused"), Path("/unused"), "", "", "lengths"),
            lambda: local_public.run(Path("/unused"), Path("/unused"), Path("/unused"), "lengths"),
            lambda: transport_public.run(Path("/unused"), Path("/unused"), "", "", "lengths", "replay"),
        ]
        with patch("subprocess.Popen") as launch:
            for attempt in attempts:
                with self.subTest(attempt=attempt), self.assertRaises(ValueError):
                    attempt()
            launch.assert_not_called()


if __name__ == "__main__":
    unittest.main()
