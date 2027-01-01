"""Check installer refusal and cleanup without a Rust build or network."""

import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import unittest

INSTALLER = Path(__file__).resolve().with_name("install-linux.py")
SETUP = INSTALLER.with_name("setup-duckdb.sh")


class InstallTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        (self.root / "libduckdb.so").write_bytes(b"wrong library")

    def rejected(self, prefix, message):
        result = subprocess.run(
            [sys.executable, INSTALLER, prefix], cwd=self.root, text=True,
            env=dict(os.environ, GEOX_DUCKDB_LIB_DIR=str(self.root)),
            capture_output=True, timeout=10,
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(message, result.stderr)

    def test_existing_directory_and_symlink(self):
        marker = self.root / "marker"
        marker.write_text("preserved")
        self.rejected(self.root, "File exists")
        self.assertEqual(marker.read_text(), "preserved")
        link = self.root / "link"
        link.symlink_to(self.root / "absent")
        self.rejected(link, "File exists")
        self.assertTrue(link.is_symlink())
        self.assertFalse(link.exists())

    def test_invalid_prefix(self):
        self.rejected("relative", "absolute")
        for name in ["one:two", "$ORIGIN", "break\nline"]:
            self.rejected(self.root / name, "directive character")
        for name in ["missing", "libduckdb.so"]:
            self.rejected(self.root / name / ".." / "new", "existing directory")
            self.assertFalse((self.root / "new").exists())

    def test_only_regular_libraries_are_copied(self):
        library = self.root / "libduckdb.so"
        library.unlink()
        os.mkfifo(library)
        self.rejected(self.root / "new", "regular DuckDB library")
        self.assertFalse((self.root / "new").exists())

    def test_bad_library_cleans_fresh_prefix(self):
        prefix = self.root / "new prefix"
        self.rejected(prefix, "expected the pinned DuckDB")
        self.assertFalse(prefix.exists())
        self.assertEqual((self.root / "libduckdb.so").read_bytes(), b"wrong library")

    def test_setup_preserves_cache_conflicts_without_downloading(self):
        # Prevent a real download even if refusal regresses.
        curl = self.root / "curl"
        curl.write_text("#!/bin/sh\ntouch attempted-download\nexit 1\n")
        curl.chmod(0o700)
        cache = self.root / "v2.0.1"
        cache.mkdir()
        library = cache / "libduckdb.so"
        env = dict(os.environ, GEOX_DEPS=str(self.root), PATH=f"{self.root}:/usr/bin:/bin")
        for kind in ["file", "dangling link", "directory"]:
            if kind == "file":
                library.write_text("preserved")
            elif kind == "dangling link":
                library.unlink()
                library.symlink_to("missing")
            else:
                library.unlink()
                library.mkdir()
            before = library.lstat()
            result = subprocess.run([SETUP], cwd=self.root, env=env, text=True,
                                    capture_output=True, timeout=10)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("fresh GEOX_DEPS", result.stderr)
            self.assertFalse((self.root / "attempted-download").exists())
            self.assertEqual(library.lstat(), before)
            if kind == "file":
                self.assertEqual(library.read_text(), "preserved")

    def test_skill_must_describe_the_reported_versions(self):
        installer = runpy.run_path(str(INSTALLER))
        share = INSTALLER.parents[1]
        path = installer["SKILL"]
        versions = dict(compiler="0.1.0-dev", language="0.1", diagnostics=1, ir=5)
        skill = dict(schema_version=1, path=path, markdown=(share / path).read_text(),
                     compiler=versions["compiler"], language=versions["language"])
        installer["verify_skill"](share, versions, skill)
        with self.assertRaisesRegex(RuntimeError, "installed skill"):
            installer["verify_skill"](share, dict(versions, ir=4), skill)


if __name__ == "__main__":
    unittest.main()
