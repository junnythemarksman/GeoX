import json
from pathlib import Path
import unittest

import codex_public_pilot as pilot


def events(action=None):
    objects = [
        {"type": "thread.started", "thread_id": "thread-1"},
        {"type": "turn.started"},
        {"type": "item.completed", "item": {"type": "agent_message", "phase": "final_answer",
                                               "text": json.dumps(action or {"tool": "finish", "value": ""})}},
        {"type": "turn.completed", "usage": {"input_tokens": 123, "output_tokens": 5}},
    ]
    return [json.dumps(o).encode() for o in objects]


class PublicPilotTests(unittest.TestCase):
    def test_parses_action_and_usage(self):
        thread, action, usage = pilot.parse_events(events())
        self.assertEqual(thread, "thread-1")
        self.assertEqual(action, {"tool": "finish", "value": ""})
        self.assertEqual(usage, {"input_tokens": 123, "output_tokens": 5})

    def test_rejects_tool_execution_and_incomplete_usage(self):
        with self.assertRaises(pilot.PilotError):
            pilot.parse_events(events() + [b'{"type":"item.completed","item":{"type":"command_execution"}}'])
        with self.assertRaises(pilot.PilotError):
            pilot.parse_events(events()[:-1])

    def test_rejects_invalid_actions_and_duplicate_keys(self):
        with self.assertRaises(pilot.PilotError):
            pilot.parse_events(events({"tool": "finish", "value": 1}))
        malformed = events()
        malformed[0] = b'{"type":"thread.started","thread_id":"a","thread_id":"b"}'
        with self.assertRaises(ValueError):
            pilot.parse_events(malformed)

    def test_public_tasks_and_codex_restrictions(self):
        self.assertEqual(set(pilot.TASKS), {"regions", "strict", "lengths", "blocks", "zones"})
        for index in pilot.TASKS.values():
            self.assertNotIn("decision", pilot.tool_cases.development()[index])
        cmd = pilot.command(Path("/codex"), Path("/workspace"), Path("/schema"))
        for flag in ("--ephemeral", "--no-subagents", "--no-read-memories", "--ignore-user-config"):
            self.assertIn(flag, cmd)
        self.assertIn("read-only", cmd)

    def test_failure_is_reportable_by_broker(self):
        self.assertIsInstance(pilot.PilotError("failed"), ValueError)


if __name__ == "__main__":
    unittest.main()
