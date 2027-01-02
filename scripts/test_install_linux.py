"""Check Linux packaging, refusal and cleanup without a Rust build or network."""

import io
import json
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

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

    def test_bounded_prefix_avoids_reserved_mounts(self):
        main = runpy.run_path(str(INSTALLER))["main"]
        alias = self.root / "alias"
        alias.symlink_to("/proc")
        # Stop at the first mkdir in every case, including a regression.
        with patch.dict(os.environ, GEOX_DUCKDB_LIB_DIR=str(self.root)), \
                patch.object(Path, "mkdir", autospec=True, side_effect=FileExistsError) as mkdir:
            for prefix in ("/work", "/tools", "/proc", "/sys", "/dev", "/bounded.py", str(alias / "new")):
                with self.subTest(prefix=prefix), patch.object(sys, "argv", [str(INSTALLER), prefix]), \
                        patch.object(sys, "stderr", io.StringIO()) as stderr, self.assertRaises(SystemExit):
                    main()
                self.assertIn("bounded execution namespace", stderr.getvalue())
                mkdir.assert_not_called()
            with patch.object(sys, "argv", [str(INSTALLER), "--developer-unbounded", "/work"]), \
                    self.assertRaises(FileExistsError):
                main()
            mkdir.assert_called_once_with(Path("/work"), mode=0o700)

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

    def install(self, *flags, refusal=None):
        """Stub the toolchain and engine checks. Exercise the real installed launcher."""
        prefix = self.root / "new prefix"
        library = prefix / "lib/libduckdb.so"
        engine = prefix / ("bin/geox" if "--developer-unbounded" in flags else "libexec/geox/geox")
        versions = dict(compiler="0.1.0-dev", language="0.1", diagnostics=1, ir=5)
        real_run = subprocess.run

        def run(argv, **kwargs):
            if argv[0] == SETUP:
                self.assertEqual(argv[1:], ["--verify", library])
                self.assertEqual(library.read_bytes(), b"wrong library")
            elif argv[0] == "cargo":
                self.assertIn("--offline", argv)
                env = kwargs["env"]
                self.assertEqual(env["GEOX_DUCKDB_LIB_DIR"], str(library.parent))
                release = Path(env["CARGO_TARGET_DIR"]) / argv[argv.index("--target") + 1] / "release"
                release.mkdir(parents=True)
                # Direct execution succeeds even for preview and run, making
                # any fallback from the installed entry point observable.
                payload = json.dumps({"versions": versions})
                (release / "geox").write_text(f"#!/bin/sh\necho '{payload}'\n")
                (release / "geox-worker").write_text("#!/bin/sh\nexit 99\n")
                for name in ("geox", "geox-worker"):
                    (release / name).chmod(0o755)
            elif argv[0] == sys.executable and Path(argv[2]).name == "acceptance.py":
                self.assertEqual(argv[3], engine)
            elif argv[:4] == ["/usr/bin/python3", "-I", "-B", "-c"]:
                self.assertEqual(argv[-1], prefix / "libexec/geox")
                return real_run(argv, capture_output=True, **kwargs)
            elif argv[0] == engine:
                if argv[1] == "agent":
                    path = "skills/geox/SKILL.md"
                    skill = dict(schema_version=1, path=path, compiler=versions["compiler"],
                                 language=versions["language"],
                                 markdown=(prefix / "share/geox" / path).read_text())
                    return subprocess.CompletedProcess(argv, 0, json.dumps({"skill": skill}))
                if argv[1] == "docs":
                    docs = dict(results=[dict(name="h3")], builtin=dict(name="h3"))
                    return subprocess.CompletedProcess(argv, 0, json.dumps({"docs": docs}))
                if argv[1] == "preview":
                    self.assertFalse(library.exists())
                    return subprocess.CompletedProcess(argv, 3, '{"diagnostics":[{"code":"GX-RUN-002"}]}')
                return real_run(argv, **kwargs)
            elif argv[0] == prefix / "bin/locyx" and argv[1] == "run" and refusal is not None:
                return subprocess.CompletedProcess(argv, *refusal)
            elif argv[0] in (prefix / "bin/geox", prefix / "bin/locyx", "sha256sum"):
                return real_run(argv, **kwargs)
            else:
                self.fail(f"unexpected installer command {argv!r}")
            return subprocess.CompletedProcess(argv, 0)

        with patch.dict(os.environ, GEOX_DUCKDB_LIB_DIR=str(self.root)), \
                patch.object(sys, "argv", [str(INSTALLER), *flags, str(prefix)]), \
                patch.object(subprocess, "run", side_effect=run), \
                patch.object(subprocess, "check_output", side_effect=lambda *a, env, **k:
                             "rustc " + env["RUSTUP_TOOLCHAIN"]), patch("builtins.print"):
            runpy.run_path(str(INSTALLER), run_name="__main__")
        self.assertEqual(library.read_bytes(), b"wrong library")
        self.assertTrue(os.access(engine, os.X_OK))
        self.assertTrue(os.access(engine.with_name("geox-worker"), os.X_OK))
        manifest = (prefix / "SHA256SUMS").read_text()
        runtime = prefix / "share/geox/docs/runtime-notices"
        checks = (runtime / "SHA256SUMS").read_text().splitlines()
        self.assertEqual(len(checks), 22)
        self.assertEqual({p.name for p in runtime.iterdir()},
                         {"SHA256SUMS", *(line.split("  ", 1)[1] for line in checks)})
        self.assertIn("  share/geox/docs/runtime-notices/SHA256SUMS\n", manifest)
        for line in checks:
            digest, name = line.split("  ", 1)
            self.assertIn(f"{digest}  share/geox/docs/runtime-notices/{name}\n", manifest)
        subprocess.run(["sha256sum", "--check", "--quiet", "--strict", "SHA256SUMS"],
                       cwd=runtime, check=True)
        for notice in ("THIRD_PARTY_NOTICES.md", "docs/evidence/source-notice-draft.md",
                       "docs/evidence/third-party-notice-draft.md", "docs/evidence/LICENSES-cargo.md",
                       "docs/evidence/LICENSES-native.md", "docs/evidence/cargo-inventory-linux-x86_64.json"):
            destination = Path("share/geox") / notice
            self.assertEqual((prefix / destination).read_bytes(), (INSTALLER.parents[1] / notice).read_bytes())
            self.assertIn(f"  {destination}\n", manifest)
        return prefix

    def test_missing_license_appendix_cleans_prefix(self):
        real_copy = shutil.copyfile

        def copyfile(source, destination, **kwargs):
            if source.name == "LICENSES-native.md":
                raise FileNotFoundError(source)
            return real_copy(source, destination, **kwargs)

        with patch.object(shutil, "copyfile", side_effect=copyfile), \
                self.assertRaisesRegex(SystemExit, "LICENSES-native.md"):
            self.install()
        self.assertFalse((self.root / "new prefix").exists())

    def test_altered_runtime_notices_abort_installation(self):
        real_copy = shutil.copyfile

        def copyfile(source, destination, **kwargs):
            result = real_copy(source, destination, **kwargs)
            if source.parent.name == "runtime-notices" and source.name == damaged:
                destination.write_bytes(b"changed")
            return result

        for damaged in ("SHA256SUMS", "addr2line-0.25.1-LICENSE-MIT",
                        "miniz_oxide-0.8.9-LICENSE", "icu-data-2026f-LICENSE"):
            with self.subTest(damaged=damaged), patch.object(shutil, "copyfile", side_effect=copyfile), \
                    self.assertRaisesRegex(SystemExit, "runtime notice"):
                self.install()
            self.assertFalse((self.root / "new prefix").exists())

    def test_runtime_notice_versions_match_build(self):
        root = INSTALLER.parents[1]
        guide = (root / "docs/runtime-notices/README.md").read_text()
        self.assertIn('channel = "1.95.0"', (root / "rust-toolchain.toml").read_text().splitlines())
        self.assertIn("version=2.0.1", SETUP.read_text().splitlines())
        self.assertIn("## Rust 1.95.0", guide)
        self.assertIn("## DuckDB 2.0.1 embedded data", guide)

    def test_notice_generation_refuses_unverified_archives(self):
        notices = runpy.run_path(str(INSTALLER.with_name("release-notices.py")))
        cache = self.root / "cache"
        cache.mkdir()
        archive = cache / "example-1.2.3.crate"
        archive.write_bytes(b"changed")
        package = dict(name="example", version="1.2.3", license="MIT")
        with self.assertRaisesRegex(ValueError, "checksum-matched Cargo archive"):
            list(notices["package_texts"](self.root, package, "0" * 64))
        with self.assertRaisesRegex(ValueError, "pinned DuckDB"):
            notices["native"](archive)

    def test_asset_manifest_excludes_private_data_and_refuses_symlinks(self):
        assets = runpy.run_path(str(INSTALLER.with_name("release-notices.py")))["assets"]
        private = self.root / ".geox-private"
        private.mkdir()
        (private / "capture.json").write_bytes(b"private")
        examples = self.root / "examples"
        examples.mkdir()
        with patch.dict(assets.__globals__, ROOT=self.root), \
                patch.object(sys, "stdout", io.StringIO()) as output:
            assets()
            self.assertEqual(output.getvalue(), "")
            (examples / "alias").symlink_to(private)
            with self.assertRaisesRegex(ValueError, "regular files"):
                assets()
            self.assertEqual(output.getvalue(), "")

    def test_default_installs_bounded_entry(self):
        prefix = self.install()
        entry = prefix / "bin/geox"
        private = prefix / "libexec/geox"
        self.assertEqual({p.name for p in entry.parent.iterdir()}, {"geox", "locyx"})
        self.assertEqual(entry.readlink(), Path("../libexec/geox/geox_preview_entry.py"))
        self.assertEqual((prefix / "bin/locyx").readlink(), entry.readlink())
        self.assertEqual((prefix / "bin/locyx").resolve(strict=True), entry.resolve(strict=True))
        for command in (entry, prefix / "bin/locyx"):
            version = subprocess.run([command, "--version", "--json"], cwd=self.root,
                                     capture_output=True, timeout=10)
            self.assertEqual(version.returncode, 0)
            self.assertEqual(json.loads(version.stdout)["versions"]["language"], "0.1")
        self.assertEqual(entry.resolve(strict=True), private / "geox_preview_entry.py")
        helpers = ("geox_bounded.py", "volume_preflight.py", "geox_trusted.py",
                   "check_aggregate_parent.py", "check_trusted_launcher.py")
        for name in ("geox_preview_entry.py", *helpers):
            self.assertEqual((private / name).read_bytes(), INSTALLER.with_name(name).read_bytes())
        for name in helpers:
            module = private / name
            hidden = module.rename(module.with_suffix(".hidden"))
            try:
                result = subprocess.run([entry, "run", "main.geox", "--output", "out.json", "--json"],
                                        cwd=self.root, capture_output=True, timeout=10)
                self.assertEqual(result.returncode, 125)
                self.assertEqual(result.stdout, b"")
                self.assertIn(b"installation", result.stderr)
                self.assertFalse((self.root / "out.json").exists())
            finally:
                hidden.rename(module)
        result = subprocess.run([prefix / "bin/locyx", "run", "main.geox", "--output", "out.json", "--json"],
                                cwd=self.root, capture_output=True, timeout=10)
        self.assertEqual(result.returncode, 125)
        self.assertFalse((self.root / "out.json").exists())

    def test_developer_install_requires_explicit_flag(self):
        prefix = self.root / "new prefix"
        result = subprocess.run([sys.executable, INSTALLER, "--developer", prefix],
                                env=dict(os.environ, GEOX_DUCKDB_LIB_DIR=str(self.root)),
                                capture_output=True, timeout=10)
        self.assertEqual(result.returncode, 2)
        self.assertIn(b"unrecognized arguments", result.stderr)
        self.assertFalse(prefix.exists())
        prefix = self.install("--developer-unbounded")
        self.assertFalse((prefix / "bin/geox").is_symlink())
        self.assertFalse((prefix / "libexec").exists())
        self.assertEqual({p.name for p in (prefix / "bin").iterdir()}, {"geox", "locyx", "geox-worker"})
        self.assertEqual((prefix / "bin/locyx").readlink(), Path("geox"))

    def test_unexpected_bounded_smoke_response_cleans_prefix(self):
        expected = b"Bounded job unavailable or incomplete. Check for a committed file.\n"
        for reply in [(0, b"", expected), (1, b"", expected), (125, b"", b"installation failed\n"),
                      (125, b'{"ok":true}\n', expected)]:
            with self.subTest(reply=reply):
                with self.assertRaisesRegex(SystemExit, "bounded entry point"):
                    self.install(refusal=reply)
                self.assertFalse((self.root / "new prefix").exists())

    def test_missing_or_broken_supervisor_module_cleans_prefix(self):
        real_copy = shutil.copyfile

        def copyfile(source, destination, **kwargs):
            if source == INSTALLER.with_name("volume_preflight.py"):
                if fault == "missing":
                    raise FileNotFoundError(source)
                # The launcher also reports 125 on an import failure.
                destination.write_text("" if fault == "empty" else "raise ImportError('broken preflight')\n")
                return destination
            return real_copy(source, destination, **kwargs)

        for fault, error in [("missing", "volume_preflight.py"), ("broken", "non-zero exit status"),
                             ("empty", "non-zero exit status")]:
            with self.subTest(fault=fault), patch.object(shutil, "copyfile", side_effect=copyfile), \
                    self.assertRaisesRegex(SystemExit, error):
                self.install()
            self.assertFalse((self.root / "new prefix").exists())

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
