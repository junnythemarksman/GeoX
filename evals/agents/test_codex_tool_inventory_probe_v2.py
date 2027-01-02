import unittest

import codex_tool_inventory_probe_v2 as probe


class ToolMetadataTests(unittest.TestCase):
    def test_embedded_names_are_detected_even_when_top_level_is_empty(self):
        body = {"tools": [], "input": [{"type": "additional_tools", "tools": [
            {"name": "functions", "tools": [{"name": "exec"}, {"name": "wait"}]}
        ]}]}
        self.assertEqual(probe.names(body["tools"]), [])
        self.assertEqual(probe.nested_names(body["input"][0]["tools"]), ["functions", "exec", "wait"])

    def test_name_filter_does_not_emit_descriptions(self):
        value = {"name": "safe_name", "description": "not a tool name", "other": {"name": "bad name"}}
        self.assertEqual(probe.nested_names(value), ["safe_name", "<other-name>"])


if __name__ == "__main__":
    unittest.main()
