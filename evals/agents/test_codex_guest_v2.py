import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

import codex_guest_batch_v2 as batch
import codex_guest_worker_v2 as worker
import isolate_broker_v2 as isolation
import tool_capture as original
import tool_capture_v2 as revised
import tool_trial_v2 as trial


class RevisedTrialTests(unittest.TestCase):
    def test_v1_is_preserved_and_v2_has_requested_budget(self):
        self.assertEqual((original.VERSION, original.LIMITS["input_tokens"]), (1, 100000))
        self.assertEqual((revised.VERSION, revised.LIMITS["input_tokens"]), (2, 500000))
        self.assertEqual(revised.LIMITS["turns"], 24)
        self.assertEqual(isolation.BRIDGE.name, "tool_capture_v2.py")

    def test_v2_public_packet_omits_grading_data(self):
        task = {"prompt": "public", "dataset": "routes", "schema": {"x": "Int64"},
                "zones": False, "control": "private", "runs": ["private"]}
        value = {"tasks": [task], "schedule": {"key": (0, 0, "baseline")},
                 "fingerprint": {"binaries": {"baseline": {"cli": "hash"}},
                                 "evaluator": {"tool_capture_v2.py": "broker"}}}
        with patch.object(trial.corpus, "manifest", return_value="public manifest"):
            packet = trial.packet(value, "key")
        self.assertEqual(packet["protocol"], 2)
        self.assertNotIn("control", json.dumps(packet))
        self.assertNotIn("runs", json.dumps(packet))

    def test_v2_resume_flags_and_event_rejection(self):
        self.assertIn("--no-subagents", worker.command(None))
        self.assertEqual(worker.command("thread")[-3:], ["resume", "thread", "-"])
        with self.assertRaises(ValueError):
            worker.parse_events([b'{"type":"item.started","item":{"type":"command_execution"}}'])

    def test_guest_script_pin_failure(self):
        directory = "/home/junny/.geox-codex-public-1234567890abcdef"
        lines = [revised.file_hash(Path(batch.__file__).with_name(n)) + "  " + directory + "/" + n
                 for n in batch.FILES]
        lines.append("a" * 64 + "  /home/junny/.local/bin/codex")
        with patch.object(batch.subprocess, "run", return_value=Mock(stdout=("\n".join(lines) + "\n").encode())):
            self.assertEqual(set(batch.guest_pins(["ssh", "guest"], directory)), set(batch.FILES) | {"codex_executable"})
        lines[0] = "0" * 64 + "  " + directory + "/" + batch.FILES[0]
        with patch.object(batch.subprocess, "run", return_value=Mock(stdout=("\n".join(lines) + "\n").encode())):
            with self.assertRaises(ValueError):
                batch.guest_pins(["ssh", "guest"], directory)

    def test_attempt_markers_are_exclusive(self):
        with tempfile.TemporaryDirectory() as temp:
            marker = Path(temp) / "attempt.json"
            batch.durable(marker, {"attempt": 1})
            with self.assertRaises(FileExistsError):
                batch.durable(marker, {"attempt": 2})
            self.assertEqual(revised.load(marker), {"attempt": 1})

    def test_enabled_or_missing_tool_feature_blocks_heldout(self):
        directory = "/home/junny/.geox-codex-public-1234567890abcdef"
        def output(enabled=None, omit=None):
            return ("\n".join(name + " stable " + ("true" if name == enabled else "false")
                              for name in batch.DISABLED_FEATURES if name != omit) + "\n").encode()
        with patch.object(batch.subprocess, "run", return_value=Mock(stdout=output())):
            self.assertEqual(set(batch.verify_tool_features(["ssh", "guest"], directory)),
                             set(batch.DISABLED_FEATURES))
        with patch.object(batch.subprocess, "run", return_value=Mock(stdout=output(enabled="unified_exec"))):
            self.assertEqual(batch.verify_tool_features(["ssh", "guest"], directory)["unified_exec"], "true")
        for payload in (output(enabled="shell_tool"), output(omit="shell_tool")):
            with self.subTest(payload=payload), patch.object(batch.subprocess, "run", return_value=Mock(stdout=payload)):
                with self.assertRaises(batch.ToolRestrictionError):
                    batch.verify_tool_features(["ssh", "guest"], directory)

    def test_fake_provider_schema_must_be_empty_on_resume(self):
        directory = "/home/junny/.geox-codex-public-1234567890abcdef"
        evidence = {"scope": "fake_provider_initial_and_resume", "initial_tools": [], "resumed_tools": []}
        with patch.object(batch.subprocess, "run", return_value=Mock(stdout=json.dumps(evidence).encode())):
            self.assertEqual(batch.verify_tool_schemas(["ssh", "guest"], directory), evidence)
        evidence["resumed_tools"] = [{"name": "exec_command", "type": "function"}]
        with patch.object(batch.subprocess, "run", return_value=Mock(stdout=json.dumps(evidence).encode())):
            with self.assertRaises(batch.ToolRestrictionError):
                batch.verify_tool_schemas(["ssh", "guest"], directory)


if __name__ == "__main__":
    unittest.main()
