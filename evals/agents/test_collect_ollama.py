import hashlib
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

import collect_ollama as collector
import corpus
import score
import trial


class CollectionTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name) / "trial"
        self.output = Path(directory.name) / "capture"
        self.skill = corpus.HERE.parents[1] / "skills/geox/SKILL.md"
        self.model = "local:7b"
        self.tag = dict(name=self.model, details=dict(format="gguf"), digest="d" * 64)
        trial.prepare(self.root)

    def collect(self, generate):
        def api(path, payload=None):
            if path == "/api/tags":
                return {"models": [self.tag]}
            if path == "/api/version":
                return {"version": "test"}
            self.assertEqual(path, "/api/generate")
            return generate(payload)

        with patch.object(collector, "api", api):
            collector.collect(self.root / "packets", self.skill, self.output, self.model)

    def verify(self):
        raw = (self.output / "replies.json").read_bytes()
        return score.check_collection(self.output, json.loads(raw), raw)

    def test_one_independent_public_prompt_per_attempt(self):
        keys = iter(sorted(corpus.TASKS))
        before = (self.root / "replies.json").read_bytes()

        def generate(payload):
            packet = trial.packet(next(keys)).decode()
            # This equality excludes prior replies, tools, paths, seed and hidden fixtures.
            expected = f"### Offline GeoX reference\n{self.skill.read_text()}\n### Task\n{packet}\n### Answer\n"
            self.assertEqual(payload, dict(model=self.model, raw=True, stream=False,
                                           options=collector.OPTIONS, prompt=expected))
            return dict(model=self.model, response="  answer\n", done=True, eval_count=27)

        self.collect(generate)
        self.assertEqual(before, (self.root / "replies.json").read_bytes())
        replies = json.loads((self.output / "replies.json").read_bytes())
        self.assertEqual(set(replies), set(corpus.TASKS))
        for answer, in replies.values():
            self.assertEqual(answer["answer"], "  answer\n")
            self.assertEqual(answer["output_tokens"], 27)
            self.assertIsNone(answer["input_tokens"])
            self.assertEqual(answer["tool_calls"], 0)
            self.assertGreaterEqual(answer["elapsed_ms"], 0)
        self.assertEqual(self.verify(), score.digest(self.output / "collection.json"))
        with self.assertRaises(FileExistsError):
            self.collect(generate)

    def test_missing_replies_preserved_and_no_retries(self):
        failures = iter([TimeoutError(), dict(model=self.model, response="", done=False),
                         dict(model=self.model, response="x", done=True, eval_count=True)])

        def generate(payload):
            result = next(failures, dict(model=self.model, response="", done=True))
            if isinstance(result, Exception):
                raise result
            return result

        with self.assertRaisesRegex(SystemExit, "incomplete"):
            self.collect(generate)
        self.verify()
        replies = json.loads((self.output / "replies.json").read_bytes())
        self.assertEqual([len(a) for a in replies.values()], [0, 0, 0, 1, 1, 1, 1])
        self.assertEqual(replies["zones"][0]["answer"], "")
        info = json.loads((self.output / "collection.json").read_bytes())
        self.assertEqual(info["tasks"]["blocks"]["error"], "TimeoutError")
        del info["tasks"]["blocks"]["elapsed_ms"]
        (self.output / "collection.json").write_text(json.dumps(info))
        with self.assertRaises(ValueError):
            self.verify()

    def test_bad_http_replies_preserve_later_answers(self):
        def response(body, extra_bytes=0):
            if type(body) is dict:
                body = json.dumps(body).encode()
            result = Mock(status=200, length=len(body) + extra_bytes)
            result.read.return_value = body
            return result

        good = dict(model=self.model, response="answer", done=True, done_reason="length")
        with patch("http.client.HTTPConnection") as connect:
            connect.return_value.getresponse.side_effect = [
                response({"models": [self.tag]}), response({"version": "test"}),
                response(b'{"response":"first",' + json.dumps(good).encode()[1:]),
                response(b"[" * 10000 + b"]" * 10000),
                response(good, 1),
                response(b" " * (1024 * 1024) + json.dumps(good).encode()),
                response(dict(good, extra=float("nan"))),
                response(dict(good, eval_count=257)),
                response(good),
            ]
            with self.assertRaisesRegex(SystemExit, "incomplete"):
                collector.collect(self.root / "packets", self.skill, self.output, self.model)
            self.assertEqual(connect.call_count, 9)
        self.verify()
        replies = json.loads((self.output / "replies.json").read_bytes())
        self.assertEqual([len(a) for a in replies.values()], [0] * 6 + [1])
        info = json.loads((self.output / "collection.json").read_bytes())
        self.assertTrue(info["tasks"]["zones"]["limit_reached"])
        # JSON nesting limits vary with the Python build.
        self.assertIn(info["tasks"]["export"]["error"], ("RecursionError", "ValueError"))

    def test_completion_validation_and_capture_size(self):
        good = dict(model=self.model, response="answer", done=True)
        for change in (dict(done_reason="load"), dict(prompt_eval_count=4097), dict(response=None),
                       dict(model="other"), dict(response="x" * 24001), dict(response="\udfff")):
            with self.assertRaises(ValueError):
                collector.attempt(dict(good, **change), self.model, 0)
        self.collect(lambda payload: dict(good, response="\0" * 24000))
        self.assertLess((self.output / "replies.json").stat().st_size, 1024 * 1024)
        self.verify()

    def test_metadata_must_match_version_and_attempts(self):
        self.collect(lambda payload: dict(model=self.model, response="answer", done=True))
        metadata = self.output / "collection.json"
        info = json.loads(metadata.read_bytes())
        for change in (dict(model=""), dict(digest="x" * 64), dict(service_version=None),
                       dict(version=1), dict(version=2.0), dict(timeout_seconds=180.0),
                       dict(options=dict(collector.OPTIONS, temperature=False))):
            metadata.write_text(json.dumps(dict(info, **change)))
            with self.assertRaises(ValueError):
                self.verify()
        info["tasks"]["regions"]["limit_reached"] = 1
        metadata.write_text(json.dumps(info))
        with self.assertRaises(ValueError):
            self.verify()

    def test_published_pilot_links_frozen_collector_and_public_prompts(self):
        import collect_ollama_v1 as original

        self.skill = score.ARCHIVED_SKILL
        metadata = corpus.HERE / "pilot-sqlcoder-collection.json"
        info = json.loads(metadata.read_bytes())
        report = json.loads((corpus.HERE / "pilot-sqlcoder.json").read_bytes())
        self.assertEqual(info["collector_sha256"], score.digest(Path(original.__file__)))
        self.assertEqual(report["collection_sha256"], score.digest(metadata))
        self.assertEqual(report["capture_sha256"], info["capture_sha256"])
        self.assertEqual(info["skill_sha256"], score.digest(self.skill))
        for key in corpus.TASKS:
            packet = trial.packet(key)
            prompt = original.request(info["model"], self.skill.read_text(), packet.decode())["prompt"]
            self.assertEqual(info["tasks"][key]["prompt_sha256"], original.sha(prompt.encode()))
            self.assertEqual(info["tasks"][key]["packet_sha256"], original.sha(packet))

    def test_archived_skill_replays_only_with_the_pinned_bytes(self):
        self.skill = score.ARCHIVED_SKILL
        self.assertEqual(score.digest(self.skill), score.ARCHIVED_SHA256)
        self.collect(lambda _: dict(model=self.model, response="test", done=True))
        self.verify()
        tampered = self.root / "changed.md"
        tampered.write_bytes(self.skill.read_bytes() + b"!")
        with patch.object(score, "ARCHIVED_SKILL", tampered), self.assertRaises(ValueError):
            self.verify()

    def test_drift_prevents_import(self):
        def generate(payload):
            return dict(model=self.model, response="some answer", done=True)

        self.collect(generate)
        metadata = self.output / "collection.json"
        raw = metadata.read_bytes()
        for key in ("skill_sha256", "collector_sha256", "capture_sha256", "packet_sha256",
                    "prompt_sha256"):
            info = json.loads(raw)
            record = info if key in info else info["tasks"]["regions"]
            record[key] = hashlib.sha256(b"changed").hexdigest()
            metadata.write_text(json.dumps(info))
            with self.assertRaises(ValueError):
                self.verify()
        metadata.write_bytes(raw)
        replies = self.output / "replies.json"
        replies.write_bytes(replies.read_bytes() + b" ")
        with self.assertRaises(ValueError):
            self.verify()

    def test_declines_unavailable_and_remote_models_before_inference(self):
        for overrides in (dict(name="other"), dict(name="example:cloud"), dict(remote_host="x"),
                          dict(remote_model="x"), dict(details=dict(format="unknown"))):
            tag = dict(self.tag, **overrides)
            with patch.object(collector, "api", return_value=dict(models=[tag])) as api:
                with self.assertRaises(ValueError):
                    collector.local_digest(tag["name"] if "cloud" in tag["name"] else self.model)
                api.assert_called_once_with("/api/tags")

    def test_does_not_follow_redirects(self):
        with patch("http.client.HTTPConnection") as connect:
            connect.return_value.getresponse.return_value.status = 307
            with self.assertRaises(ValueError):
                collector.api("/api/generate", {"prompt": "public"})
            connect.assert_called_once_with("127.0.0.1", 11434, timeout=collector.TIMEOUT)
            self.assertEqual(connect.return_value.request.call_count, 1)
