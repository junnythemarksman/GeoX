import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import tool_capture_v4 as broker


class SearchHandoffTests(unittest.TestCase):
    def run_session(self, queries):
        packet = {"protocol": broker.VERSION, "cli": "hash", "broker": "hash",
                  "task": {"prompt": "public", "dataset": "d", "schema": {}, "zones": False},
                  "manifest": ""}
        actions = [{"tool": "edit", "value": "from d"}]
        actions.extend({"tool": "search", "value": q} for q in queries)
        actions.append({"tool": "finish", "value": ""})
        turns = iter({"action": action, "input_tokens": 1, "output_tokens": 1} for action in actions)
        feedback = []
        def exchange(value):
            feedback.append(value)
            return next(turns)
        with patch.object(broker, "file_hash", return_value="hash"), \
             patch.object(broker, "invoke", return_value={"ok": True, "diagnostics": []}) as invoke:
            result = broker.session(Path("/fake/geox"), packet, exchange)
        return result, feedback, invoke.call_args_list

    def test_printable_punctuation_and_dash_are_single_operands(self):
        queries = ["=distance", "--json", "$(echo harmless)", "é" * 128]
        result, _, calls = self.run_session(queries)
        self.assertEqual(result["stop"], "finished")
        self.assertEqual([c.args[2] for c in calls], [["docs", "search", "--", q] for q in queries])

    def test_empty_control_and_oversize_are_recoverable_without_dispatch(self):
        queries = ["", "  ", "a\nb", "a\x00b", "é" * 129]
        result, feedback, calls = self.run_session(queries)
        self.assertEqual(result["stop"], "finished")
        self.assertEqual(calls, [])
        self.assertEqual(sum(f.get("error") == "invalid_search_query" for f in feedback), len(queries))

    def test_unknown_tool_is_still_denied(self):
        packet = {"protocol": broker.VERSION, "cli": "hash", "broker": "hash",
                  "task": {"prompt": "public", "dataset": "d", "schema": {}, "zones": False},
                  "manifest": ""}
        with patch.object(broker, "file_hash", return_value="hash"), patch.object(broker, "invoke") as invoke:
            result = broker.session(Path("/fake/geox"), packet,
                                    lambda _: {"action": {"tool": "run", "value": ""},
                                               "input_tokens": 1, "output_tokens": 1})
        self.assertEqual(result["stop"], "denied")
        invoke.assert_not_called()

    def test_json_option_precedes_terminator(self):
        with tempfile.TemporaryDirectory() as directory:
            script = Path(directory) / "geox"
            script.write_text('#!/usr/bin/python3\nimport json,sys\nprint(json.dumps({"ok":True,"diagnostics":[],"argv":sys.argv[1:]}))\n')
            script.chmod(0o700)
            result = broker.invoke(script, Path(directory), ["docs", "search", "--", "--json"])
        self.assertEqual(result["argv"], ["--json", "docs", "search", "--", "--json"])


if __name__ == "__main__":
    unittest.main()
