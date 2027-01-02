import io
import json
from pathlib import Path
import unittest
from unittest.mock import Mock, patch

import codex_guest_worker_v4 as worker
import codex_transport_public_v4 as public
import tool_capture_v4 as broker


class ReplayTransportTests(unittest.TestCase):
    def test_replay_preserves_feedback_and_actions_in_order(self):
        feedback = [{"task": "public"}, {"diagnostics": ["synthetic"]}]
        raw = b"".join(json.dumps(item).encode() + b"\n" for item in feedback)
        seen = []
        def request(history):
            seen.append(json.loads(json.dumps(history)))
            n = len(seen)
            return f"thread-{n}", {"tool": "edit" if n == 1 else "finish", "value": ""}, \
                   {"input_tokens": 1, "output_tokens": 1}
        with patch.object(worker.Path, "write_text"), patch.object(worker.sys, "stdin", Mock(buffer=io.BytesIO(raw))), \
                patch.object(worker.sys, "stdout", new_callable=io.StringIO) as output, \
                patch.object(worker, "request", side_effect=request):
            worker.serve()
        self.assertEqual(seen[0], [{"feedback": feedback[0]}])
        self.assertEqual(seen[1], [{"feedback": feedback[0]},
                                   {"action": {"tool": "edit", "value": ""}},
                                   {"feedback": feedback[1]}])
        self.assertEqual(len(output.getvalue().splitlines()), 2)

    def test_repeated_thread_fails_closed(self):
        raw = b'{}\n{}\n'
        reply = ("same-thread", {"tool": "finish", "value": ""}, {"input_tokens": 1, "output_tokens": 1})
        with patch.object(worker.Path, "write_text"), patch.object(worker.sys, "stdin", Mock(buffer=io.BytesIO(raw))), \
                patch.object(worker.sys, "stdout", new_callable=io.StringIO), patch.object(worker, "request", return_value=reply):
            with self.assertRaises(ValueError):
                worker.serve()

    def test_each_request_is_ephemeral_with_disabled_tools(self):
        cmd = worker.command()
        for flag in ("--ephemeral", "--no-subagents", "--no-read-memories"):
            self.assertIn(flag, cmd)
        self.assertEqual(cmd[cmd.index("shell_tool") - 1], "--disable")

    def test_guest_pin_verification_and_mode_scope(self):
        directory = "/home/junny/.geox-codex-public-1234567890abcdef"
        names = (*public.MODES["replay"], "codex_guest_proxy.py")
        lines = [broker.file_hash(Path(public.__file__).with_name(n)) + "  " + directory + "/" + n
                 for n in names]
        lines.append("a" * 64 + "  /home/junny/.local/bin/codex")
        with patch.object(public.subprocess, "run", return_value=Mock(stdout=("\n".join(lines) + "\n").encode())):
            self.assertEqual(set(public.pins(["ssh", "guest"], directory, "replay")), set(names) | {"codex_executable"})
        lines[0] = "0" * 64 + "  " + directory + "/" + names[0]
        with patch.object(public.subprocess, "run", return_value=Mock(stdout=("\n".join(lines) + "\n").encode())):
            with self.assertRaises(ValueError):
                public.pins(["ssh", "guest"], directory, "replay")


if __name__ == "__main__":
    unittest.main()
