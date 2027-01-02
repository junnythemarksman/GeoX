import json
import os
from pathlib import Path
import socket
import tempfile
import time
import unittest
from unittest.mock import patch, Mock

import codex_guest_public as public
import codex_guest_proxy as proxy
import codex_guest_worker as worker
import tool_capture as broker


def event_lines():
    return [json.dumps(x).encode() for x in [
        {"type": "thread.started", "thread_id": "thread-one"},
        {"type": "turn.started"},
        {"type": "item.completed", "item": {"type": "agent_message", "phase": "final_answer",
                                               "text": '{"tool":"finish","value":""}'}},
        {"type": "turn.completed", "usage": {"input_tokens": 10, "output_tokens": 2}},
    ]]


class GuestPublicTests(unittest.TestCase):
    def test_strict_event_and_usage_validation(self):
        thread, action, usage = worker.parse_events(event_lines())
        self.assertEqual((thread, action["tool"], usage["input_tokens"]), ("thread-one", "finish", 10))
        for line in (b'{"type":"item.started","item":{"type":"command_execution"}}',
                     b'{"type":"item.completed","item":{"type":"command_execution"}}',
                     b'{"type":"turn.failed"}'):
            with self.subTest(line=line), self.assertRaises(ValueError):
                worker.parse_events(event_lines() + [line])
        with self.assertRaises(ValueError):
            worker.parse_events(event_lines()[:-1])
        with self.assertRaises(ValueError):
            worker.parse_events([event_lines()[1], event_lines()[0], *event_lines()[2:]])

    def test_public_broker_only_changes_limits(self):
        with tempfile.TemporaryDirectory() as directory:
            path = public.public_broker(Path(directory))
            original = Path(broker.__file__).read_bytes()
            expected = original.replace(public.ORIGINAL_LIMITS, ("LIMITS = " + repr(public.PUBLIC_LIMITS)).encode())
            self.assertEqual(path.read_bytes(), expected)
            self.assertNotEqual(broker.file_hash(path), broker.file_hash(Path(broker.__file__)))

    def test_resume_does_not_reset_thread_or_reenable_shell(self):
        start = worker.command(None)
        resume = worker.command("thread-one")
        self.assertIn("--no-subagents", start)
        self.assertNotIn("--no-subagents", resume)
        self.assertEqual(resume[-3:], ["resume", "thread-one", "-"])
        for command in (start, resume):
            self.assertIn("shell_tool", command)
            self.assertEqual(command[command.index("shell_tool") - 1], "--disable")
            self.assertIn("--output-schema", command)

    def test_broker_denies_unapproved_actions(self):
        packet = {"protocol": broker.VERSION, "cli": "hash", "broker": "hash",
                  "task": {"prompt": "public", "dataset": "d", "schema": {}, "zones": False},
                  "manifest": ""}
        for name in ("shell", "run", "preview", "publish", "../../read"):
            with self.subTest(name=name), patch.object(broker, "file_hash", return_value="hash"), \
                    patch.object(broker, "invoke") as invoke:
                trace = broker.session(Path("/fake/geox"), packet,
                                       lambda _: {"action": {"tool": name, "value": ""},
                                                  "input_tokens": 1, "output_tokens": 1})
                self.assertEqual(trace["stop"], "denied")
                invoke.assert_not_called()

    def test_public_runner_rejects_untrusted_remote_path(self):
        with self.assertRaises(ValueError):
            public.run(Path("/no/geox"), Path("/output"), "guest;evil", "/home/x/bad", "lengths")

    def test_transport_rejects_truncated_and_oversized_lines(self):
        read_fd, write_fd = os.pipe()
        with os.fdopen(read_fd, "rb", buffering=0) as reader, os.fdopen(write_fd, "wb", buffering=0) as writer:
            public.write_line(writer, b"hello\n", time.monotonic() + 1, 6)
            self.assertEqual(public.read_line(reader, time.monotonic() + 1), b"hello\n")
            with self.assertRaises(ValueError):
                public.write_line(writer, b"too long\n", time.monotonic() + 1, 3)
            writer.write(b"partial")
            writer.close()
            with self.assertRaises(ValueError):
                public.read_line(reader, time.monotonic() + 1)

    def test_guest_script_pins_detect_drift(self):
        directory = "/home/junny/.geox-codex-public-1234567890abcdef"
        names = ("codex_guest_launch.sh", "codex_guest_worker.py", "codex_guest_proxy.py")
        lines = [broker.file_hash(Path(public.__file__).with_name(n)) + "  " + directory + "/" + n
                 for n in names]
        with patch.object(public.subprocess, "run", return_value=Mock(stdout=("\n".join(lines) + "\n").encode())):
            self.assertEqual(set(public.verify_guest_files(["ssh", "guest"], directory)), set(names))
        lines[1] = "0" * 64 + "  " + directory + "/" + names[1]
        with patch.object(public.subprocess, "run", return_value=Mock(stdout=("\n".join(lines) + "\n").encode())):
            with self.assertRaises(ValueError):
                public.verify_guest_files(["ssh", "guest"], directory)

    def test_proxy_rejects_other_destinations_and_local_addresses(self):
        self.assertEqual(proxy.destination(b"CONNECT chatgpt.com:443 HTTP/1.1\r\n\r\n"), ("chatgpt.com", 443))
        for request in (b"CONNECT 192.168.1.5:22 HTTP/1.1\r\n\r\n",
                        b"CONNECT evil.example:443 HTTP/1.1\r\n\r\n",
                        b"CONNECT chatgpt.com:80 HTTP/1.1\r\n\r\n",
                        b"GET http://chatgpt.com/ HTTP/1.1\r\n\r\n",
                        b"CONNECT chatgpt.com:443 HTTP/1.1\r\n"):
            with self.subTest(request=request), self.assertRaises(ValueError):
                proxy.destination(request)
        for ip in ("127.0.0.1", "192.168.1.5", "::1", "::ffff:192.168.1.5", "169.254.169.254", "224.0.0.1"):
            self.assertFalse(proxy.public_address(ip))

    def test_proxy_rejects_dns_resolution_to_private_address(self):
        class Client:
            def __init__(self):
                self.request = bytearray(b"CONNECT chatgpt.com:443 HTTP/1.1\r\n\r\n")
                self.response = b""

            def __enter__(self):
                return self

            def __exit__(self, *_):
                pass

            def settimeout(self, _):
                pass

            def recv(self, _):
                return bytes([self.request.pop(0)]) if self.request else b""

            def sendall(self, value):
                self.response += value

        client = Client()
        private = [(socket.AF_INET, socket.SOCK_STREAM, 0, "", ("192.168.1.5", 443))]
        with patch.object(proxy.socket, "getaddrinfo", return_value=private):
            proxy.outside_connection(client)
        self.assertTrue(client.response.startswith(b"HTTP/1.1 403 "))


if __name__ == "__main__":
    unittest.main()
