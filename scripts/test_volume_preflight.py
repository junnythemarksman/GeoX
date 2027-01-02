"""Read-only project volume checks. No mounts, devices or quotas are modified."""

import io
import json
import os
from pathlib import Path
import subprocess
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import volume_preflight as probe


ROOT = b"10 1 8:0 / / rw - ext4 /dev/test rw\n"
VOLUME = b"12 10 7:0 / /project rw,nosuid shared:2 - ext4 /dev/loop0 rw,relatime\n"


class Volume(unittest.TestCase):
    def check_mount(self, raw, path=b"/project"):
        probe.check_mount(io.BytesIO(raw), path, b"12", b"7:0")

    def test_matching_mount_and_escaped_paths(self):
        self.check_mount(ROOT + VOLUME + b"22 10 1:2 / /project2 rw - tmpfs tmpfs rw\n")
        self.check_mount(VOLUME.replace(b"/project", rb"/a\040b\011c\012d\134e"), b"/a b\tc\nd\\e")

    def test_wrong_identity_type_or_subdirectory(self):
        for old, new in [(b"12 ", b"13 "), (b"7:0", b"7:1"), (b"ext4", b"tmpfs"),
                         (b"/project", b"/other"), (b" / ", b" /subtree "),
                         (b"rw,nosuid", b"ro"), (b"rw,relatime", b"ro")]:
            with self.subTest(new=new), self.assertRaises(ValueError):
                self.check_mount(VOLUME.replace(old, new))

    def test_reject_ambiguous_or_nested_mounts(self):
        for extra in [VOLUME, b"bad\n", b"23 12 8:1 / /project/out ro - ext4 /dev/test ro\n",
                      b"24 10 7:0 / /alias rw - ext4 /dev/loop0 rw\n",
                      b"25 10 7:1 / /project rw - ext4 /dev/loop1 rw\n"]:
            with self.subTest(extra=extra), self.assertRaises(ValueError):
                self.check_mount(ROOT + VOLUME + extra)

    def test_malformed_mount_records(self):
        for raw in [VOLUME[:-1], VOLUME.replace(b"12 10", b"12 bad"),
                    VOLUME.replace(b"/dev/loop0", b""), VOLUME.replace(b"rw,relatime", b""),
                    VOLUME.replace(b"rw,relatime", b"rw extra"),
                    ROOT.replace(b"10 ", b"bad ") + VOLUME,
                    ROOT.replace(b"8:0", b"8:x") + VOLUME]:
            with self.subTest(raw=raw), self.assertRaisesRegex(ValueError, "invalid_mountinfo"):
                self.check_mount(raw)

    def test_conflicting_mount_or_superblock_flags(self):
        for field in (b"rw,nosuid", b"rw,relatime"):
            for flags in (b"ro,rw", b"rw,ro"):
                with self.subTest(field=field, flags=flags), self.assertRaises(ValueError):
                    self.check_mount(VOLUME.replace(field, flags))

    def sample(self, limit=8192, sectors=b"16\n", blocks=7, flags=0):
        vfs = SimpleNamespace(f_blocks=blocks, f_frsize=1024, f_bavail=0, f_flag=flags)
        with patch("builtins.open", return_value=io.BytesIO(ROOT + VOLUME)), \
                patch.object(Path, "read_bytes", side_effect=[b"mnt_id:\t12\n", sectors]), \
                patch.object(os, "readlink", return_value=b"/project"), \
                patch.object(os, "fstat", return_value=SimpleNamespace(st_dev=os.makedev(7, 0))), \
                patch.object(os, "fstatvfs", return_value=vfs), \
                patch.object(os, "open", return_value=42), patch.object(os, "close") as close:
            result = probe.preflight("/project", limit)
            close.assert_called_once_with(42)
            self.assertEqual(result["enforcement"], "unverified")
            return result

    def test_total_device_including_metadata_at_limit(self):
        self.assertEqual(self.sample(), dict(preflight="plausible", enforcement="unverified",
                                             max_bytes=8192, device="7:0", device_bytes=8192,
                                             filesystem_bytes=7168))

    def test_small_statvfs_or_no_free_space_cannot_mask_large_device(self):
        self.assertEqual(self.sample(limit=8191)["issue"], "device_over_limit")
        self.assertEqual(self.sample(sectors=b"1000000\n", blocks=1)["issue"], "device_over_limit")

    def test_inconsistent_or_malformed_readbacks_fail_closed(self):
        for options in [dict(limit=0), dict(limit=True), dict(blocks=0), dict(blocks=9),
                        dict(sectors=PermissionError()), dict(sectors=FileNotFoundError()),
                        dict(flags=os.ST_RDONLY), dict(sectors=b"0\n"), dict(sectors=b"-1\n"),
                        dict(sectors=b"16\n17\n"), dict(sectors=b" 16\n")]:
            with self.subTest(options=options):
                self.assertEqual(self.sample(**options)["preflight"], "blocked")

    def test_missing_or_ambiguous_fd_mount_identity(self):
        for raw in [b"", b"mnt_id:\t-1\n", b"mnt_id:\t12\nmnt_id:\t13\n",
                    b"mnt_id:garbled 12\n", b"mnt_id:\t12", b"mnt_id:\t12 extra\n"]:
            with patch.object(Path, "read_bytes", return_value=raw), self.assertRaises(ValueError):
                probe.mount_id(42)

    def test_cli_rejects_root_and_does_not_print_paths(self):
        for path in ["/", "/proc/self", "/proc/self/nonexistent"]:
            cli = subprocess.run([sys.executable, "-I", "-B", probe.__file__, path,
                                  "--max-bytes", "8192"], capture_output=True)
            self.assertEqual(cli.returncode, 1, cli.stderr)
            self.assertEqual(json.loads(cli.stdout)["preflight"], "blocked")
            self.assertNotIn(path.encode(), cli.stdout)


if __name__ == "__main__":
    unittest.main()
