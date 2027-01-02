import unittest

import codex_tool_gate as gate


class ToolGateTests(unittest.TestCase):
    def test_only_complete_empty_inventory_passes(self):
        value = {"scope": "fake_provider_initial_and_resume", "initial_tools": [], "resumed_tools": [],
                 "initial_embedded_tool_names": [], "resumed_embedded_tool_names": []}
        gate.check(value)
        for field in ("initial_tools", "resumed_tools", "initial_embedded_tool_names", "resumed_embedded_tool_names"):
            bad = dict(value)
            bad[field] = ["exec"]
            with self.subTest(field=field), self.assertRaises(ValueError):
                gate.check(bad)

    def test_missing_or_unexpected_fields_fail(self):
        for value in ({}, {"scope": "fake_provider_initial_and_resume"}, None):
            with self.subTest(value=value), self.assertRaises(ValueError):
                gate.check(value)


if __name__ == "__main__":
    unittest.main()
