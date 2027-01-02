"""Offline tests with mocked HTTPS and the actual JSON-lines broker."""

import io
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

import astra_adapter as adapter
import tool_capture as broker
import tool_trial as trial


def count(n=31):
    return dict(object="response.input_tokens", input_tokens=n)


def generation(name="decide", value="DENY", n=31, m=9, **changes):
    message = dict(type="message", role="assistant", status="completed",
                   content=[dict(type="output_text", text=json.dumps(dict(tool=name, value=value)))])
    result = dict(object="response", id="resp_" + name, model="gpt-6.3-astra",
                  reasoning=dict(effort="high"), tools=[], tool_choice="none", store=False,
                  status="completed", output=[dict(type="reasoning"), message],
                  usage=dict(input_tokens=n, output_tokens=m, total_tokens=n + m))
    result.update(changes)
    return result


class AdapterTests(unittest.TestCase):
    def setUp(self):
        # Never inspect the actual environment or allow a network connection.
        env = patch.object(adapter.os, "getenv", return_value="dummy-test-key")
        self.key = env.start()
        self.addCleanup(env.stop)
        mock_http = patch.object(adapter.http.client, "HTTPSConnection")
        self.connect = mock_http.start()
        self.addCleanup(mock_http.stop)
        self.conn = self.connect.return_value
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.audit = self.root / "audit"
        self.receipt = self.root / "receipt"
        self.cli = self.root / "geox"
        self.cli.touch()
        self.packet = dict(protocol=broker.VERSION, cli=broker.file_hash(self.cli),
                           broker=broker.file_hash(Path(broker.__file__)),
                           task=dict(prompt="Synthetic question", labels=["DENY"]),
                           manifest="private-manifest", session="private-key")
        self.command = [sys.executable, "-I", "-B", broker.__file__, self.cli,
                        self.root / "packet", self.receipt]

    def replies(self, *values):
        def response(value):
            if isinstance(value, Exception):
                return value
            if isinstance(value, int):
                return SimpleNamespace(status=value)
            raw = value if isinstance(value, bytes) else broker.encode(value)
            return SimpleNamespace(status=200, read=io.BytesIO(raw).read)
        self.conn.getresponse.side_effect = [response(value) for value in values]

    def collect(self):
        broker.frozen(self.command[-2], self.packet)
        adapter.collect(self.command, "a" * 64, self.audit)

    def requests(self):
        return [(call.args[1], json.loads(call.args[2]))
                for call in self.conn.request.call_args_list]

    def exchange(self, turns=1):
        if turns > 1:
            self.packet["task"] = dict(prompt="Synthetic question", dataset="x",
                                       schema={"x": "String"}, zones=False)
        lines = broker.encode(broker.prompt(self.packet)) + b"\n" + b"{}\n" * (turns - 1)
        sink = io.BytesIO()
        writer = SimpleNamespace(write=lambda data: sink.write(data[:3]))
        adapter.exchange(io.BytesIO(lines), writer, "dummy-test-key", io.BytesIO(), float("inf"))
        return [json.loads(raw) for raw in sink.getvalue().splitlines()]

    def test_short_pipe_writes_preserve_action(self):
        self.replies(count(), generation())
        self.assertEqual(self.exchange(), [dict(action=dict(tool="decide", value="DENY"),
                                                input_tokens=31, output_tokens=9)])

    def test_never_send_raw_packet_or_unexpected_task_fields(self):
        prompt = broker.prompt(self.packet)
        for first in (self.packet, dict(prompt, task=dict(prompt["task"], expected="DENY")),
                      dict(prompt, instructions="different"), dict(prompt, limits={})):
            reader = io.BytesIO(broker.encode(first) + b"\n")
            with self.assertRaises(adapter.Rejected):
                adapter.exchange(reader, io.BytesIO(), "dummy-test-key", io.BytesIO(), float("inf"))
        self.connect.assert_not_called()

    def test_idle_broker_exits_on_deadline(self):
        command = [sys.executable, "-I", "-B", "-c", "import sys; sys.stdin.read()"]
        with patch.dict(broker.LIMITS, seconds=1), self.assertRaisesRegex(adapter.Rejected,
                                                                       "^TimeoutError$"):
            adapter.collect(command, "a" * 64, self.audit)
        self.connect.assert_not_called()

    def test_real_broker_and_two_turn_history(self):
        self.packet["task"] = dict(prompt="Synthetic question", dataset="x", zones=False,
                                   schema={"x": "String"})
        self.replies(count(), generation("edit", "from x"), count(54), generation("finish", "", n=54))
        with patch.object(subprocess, "Popen", wraps=subprocess.Popen) as launch:
            self.collect()
        self.assertEqual(launch.call_args.kwargs["env"], {})
        self.assertTrue(launch.call_args.kwargs["close_fds"])
        self.assertNotIn("dummy-test-key", str(launch.call_args))
        trace = broker.load(self.receipt)
        self.assertEqual(trace["stop"], "finished")
        self.assertEqual(trace["answers"], ["from x"])
        self.assertEqual((trace["input_tokens"], trace["output_tokens"]), (85, 18))
        self.assertEqual(trace["isolation_log_sha256"], "a" * 64)
        log = self.audit.read_text()
        self.assertEqual(json.loads(log.splitlines()[0])["model_session"], trace["model_session"])
        self.assertTrue(json.loads(log.splitlines()[-1])["finished"])
        for forbidden in ("dummy-test-key", "from x", "Synthetic question"):
            self.assertNotIn(forbidden, log)
        self.assertEqual(self.conn.close.call_count, 4)
        for call in self.connect.call_args_list:
            self.assertEqual(call.args, ("api.openai.com",))
            self.assertTrue(0 < call.kwargs["timeout"] <= 600)
        requests = self.requests()
        self.assertEqual([url for url, _ in requests],
                         ["/v1/responses/input_tokens", "/v1/responses"] * 2)
        for k in (0, 2):
            body = requests[k][1]
            self.assertEqual(body["model"], trial.MODEL["model"])
            self.assertEqual(body["reasoning"], {"effort": trial.MODEL["reasoning"]})
            self.assertEqual(body["tools"], [])
            self.assertEqual(body["tool_choice"], "none")
            self.assertTrue(body["text"]["format"]["strict"])
            self.assertFalse(body["text"]["format"]["schema"]["additionalProperties"])
            self.assertEqual(requests[k + 1][1], dict(body, store=False,
                                                      max_output_tokens=16000 if k == 0 else 15991))
            for forbidden in ("private-manifest", "private-key", "dummy-test-key"):
                self.assertNotIn(forbidden, str(body))
        history = requests[-1][1]["input"]
        self.assertEqual([item["role"] for item in history], ["user", "assistant", "user"])
        self.assertEqual(json.loads(history[0]["content"]), broker.prompt(self.packet))
        self.assertEqual(json.loads(history[1]["content"]), {"tool": "edit", "value": "from x"})
        self.assertEqual(json.loads(history[2]["content"]), {"attempt": 1})

    def test_fresh_sessions_and_exclusive_audit(self):
        self.replies(count(), generation(), count(), generation())
        self.collect()
        previous = broker.load(self.receipt)["model_session"]
        with self.assertRaises(FileExistsError):
            adapter.collect(self.command, "a" * 64, self.audit)
        self.command[-1] = self.root / "second-receipt"
        adapter.collect(self.command, "a" * 64, self.root / "second-audit")
        self.assertNotEqual(previous, broker.load(self.command[-1])["model_session"])
        self.assertEqual(len(self.requests()), 4)
        self.assertEqual(self.requests()[0], self.requests()[2])
        self.assertEqual(len(self.requests()[2][1]["input"]), 1)

    def test_missing_key_and_bad_attestation_before_launch(self):
        with patch.object(subprocess, "Popen") as launch:
            with self.assertRaises(ValueError):
                adapter.collect(self.command, "bad", self.audit)
            self.key.return_value = ""
            with self.assertRaisesRegex(adapter.Rejected, "OPENAI_API_KEY"):
                self.collect()
            launch.assert_not_called()
        self.connect.assert_not_called()
        self.assertFalse(self.audit.exists())

    def test_no_retry_on_http_error_and_preserve_failure_receipt(self):
        self.replies(count(), 429)
        with self.assertRaisesRegex(adapter.Rejected, "429"):
            self.collect()
        self.assertEqual(self.connect.call_count, 2)
        self.assertEqual(broker.load(self.receipt)["stop"], "error")
        self.assertIn("HTTP 429", self.audit.read_text())

    def test_no_provider_error_leak_or_redirect(self):
        for error in (302, TimeoutError("dummy-test-key"), b'{"x":0,"x":1}', b'[]',
                      b' ' * (adapter.MAX_BYTES + 1)):
            with self.subTest(error=type(error)):
                self.connect.reset_mock()
                self.replies(error)
                with self.assertRaises((adapter.Rejected, TimeoutError, ValueError)):
                    self.exchange()
                self.connect.assert_called_once()
                self.conn.close.assert_called_once()
        self.replies(TimeoutError("dummy-test-key"))
        with self.assertRaisesRegex(adapter.Rejected, "^TimeoutError$"):
            self.collect()
        self.assertNotIn("dummy-test-key", self.audit.read_text())
        self.assertEqual(broker.load(self.receipt)["stop"], "error")

    def test_deadline_and_turn_limits_before_network(self):
        with self.assertRaises(TimeoutError):
            adapter.post("dummy-test-key", adapter.ENDPOINT, {}, 0)
        self.connect.assert_not_called()
        with patch.dict(broker.LIMITS, turns=1):
            self.replies(count(), generation())
            with self.assertRaisesRegex(adapter.Rejected, "turn or line"):
                self.exchange(2)
            self.assertEqual(self.connect.call_count, 2)

    def test_preflight_caps_before_request(self):
        for replies in ([count(100001)], [count(0)], [count(True)],
                        [count(), generation("edit"), count(99970)],
                        [count(), generation("edit", m=16000)]):
            with self.subTest(replies=replies):
                self.connect.reset_mock()
                self.replies(*replies)
                with self.assertRaises(adapter.Rejected):
                    self.exchange(2)
                self.assertEqual(self.connect.call_count, len(replies))

    def test_minimum_output_budget_before_preflight(self):
        for remaining in (1, 15):
            with self.subTest(remaining=remaining):
                self.connect.reset_mock()
                self.replies(count(), generation("edit", m=16000 - remaining))
                with self.assertRaisesRegex(adapter.Rejected, "token budget"):
                    self.exchange(2)
                self.assertEqual(self.connect.call_count, 2)
        self.replies(count(), generation("edit", m=15984), count(), generation("finish", ""))
        self.assertEqual(len(self.exchange(2)), 2)
        self.assertEqual(self.requests()[-1][1]["max_output_tokens"], 16)

    def test_terminal_actions_prevent_more_requests(self):
        for name in ("decide", "finish"):
            with self.subTest(name=name):
                self.connect.reset_mock()
                self.replies(count(), generation(name, ""))
                with self.assertRaisesRegex(adapter.Rejected, "terminal action"):
                    self.exchange(2)
                self.assertEqual(self.connect.call_count, 2)

    def test_reject_mismatches_before_sending_action(self):
        for reply in [generation(model="other"), generation(reasoning={"effort": "low"}),
                      generation(tools=["shell"]), generation(store=True),
                      generation(tool_choice="auto"), generation(n=32), generation(m=16001),
                      generation(m=True), generation(usage=None), generation(m=0),
                      generation(usage=dict(input_tokens=31, output_tokens=9, total_tokens=5)),
                      generation(id=""), generation(status="incomplete"), generation(output=[]),
                      generation(output=[dict(type="shell_call"), *generation()["output"]]),
                      generation(output=generation()["output"] * 2),
                      generation("edit", "x" * 32768)]:
            with self.subTest(fields=reply.keys()):
                self.replies(count(), reply)
                with self.assertRaises(adapter.Rejected):
                    self.exchange()
        self.replies(count(), generation("edit"), count(), generation("edit"))
        with self.assertRaisesRegex(adapter.Rejected, "repeated"):
            self.exchange(2)

    def test_malformed_action_and_model_supplied_usage(self):
        for text in ('{"tool":"x","tool":"edit","value":"x"}', '{"tool":1,"value":""}',
                     '{"tool":"edit","value":"x","input_tokens":2}', '[]', 'not JSON'):
            reply = generation()
            reply["output"][-1]["content"][0]["text"] = text
            self.replies(count(), reply)
            with self.assertRaises((ValueError, adapter.Rejected)):
                self.exchange()

    def test_service_usage_retained_for_incomplete_response(self):
        self.replies(count(), generation(status="incomplete", m=16000))
        with self.assertRaises(adapter.Rejected):
            self.collect()
        self.assertIn('"output_tokens":16000', self.audit.read_text())
        self.assertEqual(broker.load(self.receipt)["events"], [])


if __name__ == "__main__":
    unittest.main()
