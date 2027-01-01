"""Tests for the separately versioned 1,024-token trial collector."""

import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import collect_ollama as baseline
import collect_ollama_1024 as extended
import corpus
import score
import trial


class ExtendedBudgetTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name)
        self.trial = self.root / "trial"
        self.output = self.root / "capture"
        self.skill = corpus.HERE.parents[1] / "skills/geox/SKILL.md"
        trial.prepare(self.trial)

    def test_only_the_output_budget_changes_the_request(self):
        for key in corpus.TASKS:
            packet = trial.packet(key).decode()
            old = baseline.request("model:1", self.skill.read_text(), packet)
            new = extended.request("model:1", self.skill.read_text(), packet)
            self.assertEqual(old["prompt"], new["prompt"])
            self.assertEqual({k: v for k, v in old.items() if k != "options"},
                             {k: v for k, v in new.items() if k != "options"})
            self.assertEqual(dict(old["options"], num_predict=1024), new["options"])
            self.assertEqual(old["options"]["num_predict"], 256)

    def test_new_limit_is_checked_without_changing_baseline(self):
        reply = dict(model="model:1", response="answer", done=True, eval_count=1024)
        self.assertEqual(extended.attempt(reply, "model:1", 1)["output_tokens"], 1024)
        with self.assertRaises(ValueError):
            baseline.attempt(reply, "model:1", 1)
        with self.assertRaises(ValueError):
            extended.attempt(dict(reply, eval_count=1025), "model:1", 1)

    def test_extended_capture_and_budget_tampering(self):
        def api(path, payload=None):
            if path == "/api/tags":
                return {"models": [dict(name="model:1", details=dict(format="gguf"), digest="d" * 64)]}
            if path == "/api/version":
                return {"version": "test"}
            self.assertEqual(payload["options"]["num_predict"], 1024)
            return dict(model="model:1", response="answer", done=True, eval_count=1024,
                        done_reason="length")

        with patch.object(extended, "api", api):
            extended.collect(self.trial / "packets", self.skill, self.output, "model:1")
        raw = (self.output / "replies.json").read_bytes()
        metadata = self.output / "collection.json"
        info = json.loads(metadata.read_bytes())
        self.assertEqual(info["version"], 3)
        self.assertEqual(score.check_collection(self.output, json.loads(raw), raw), score.digest(metadata))
        for version, limit in ((2, 1024), (3, 256)):
            changed = dict(info, version=version, options=dict(info["options"], num_predict=limit))
            metadata.write_text(json.dumps(changed))
            with self.assertRaises(ValueError):
                score.check_collection(self.output, json.loads(raw), raw)


if __name__ == "__main__":
    unittest.main()
