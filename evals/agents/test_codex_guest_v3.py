import unittest
from pathlib import Path
from unittest.mock import patch

import codex_guest_batch_v3 as batch
import codex_guest_worker_v3 as worker
import isolate_broker_v3 as isolation
import tool_capture_v2 as prior
import tool_capture_v3 as broker


class UncappedProtocolTests(unittest.TestCase):
    def test_v3_removes_cumulative_token_thresholds(self):
        self.assertEqual(prior.LIMITS["input_tokens"], 500000)
        self.assertEqual(broker.VERSION, 3)
        self.assertIsNone(broker.LIMITS["input_tokens"])
        self.assertIsNone(broker.LIMITS["output_tokens"])
        self.assertEqual(isolation.BRIDGE.name, "tool_capture_v3.py")

    def test_large_usage_is_not_a_token_limit_stop(self):
        packet = {"protocol": broker.VERSION, "cli": "hash", "broker": "hash",
                  "task": {"prompt": "public", "dataset": "d", "schema": {}, "zones": False},
                  "manifest": ""}
        turns = iter([{"action": {"tool": "edit", "value": "from d"},
                       "input_tokens": 900000, "output_tokens": 20000},
                      {"action": {"tool": "finish", "value": ""},
                       "input_tokens": 1000000, "output_tokens": 30000}])
        with patch.object(broker, "file_hash", return_value="hash"):
            result = broker.session(Path("/fake/geox"), packet, lambda _: next(turns))
        self.assertEqual(result["stop"], "finished")
        self.assertEqual(result["input_tokens"], 1900000)
        self.assertEqual(result["output_tokens"], 50000)

    def test_guest_reuses_session_and_checks_tool_events(self):
        self.assertEqual(worker.command("thread")[-3:], ["resume", "thread", "-"])
        with self.assertRaises(ValueError):
            worker.parse_events([b'{"type":"item.started","item":{"type":"command_execution"}}'])
        self.assertIn("codex_guest_worker_v3.py", batch.FILES)


if __name__ == "__main__":
    unittest.main()
