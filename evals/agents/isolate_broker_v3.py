r"""Linux bubblewrap launcher for one GeoX broker session (Ubuntu merged /usr).

After astra_adapter.py's --, pass these arguments with absolute paths:

    /usr/bin/python3 -I -B /path/isolate_broker.py /path/geox \
        /packets/KEY.json /private/staging/KEY/KEY.json

Use the frozen packet's 32-hex session key. Create only staging (0700).
This launcher creates KEY once, even on a failed launch. Never retry it.
After all sessions finish, review and copy the individual KEY.json receipts
to the separate flat directory for freeze. Keep audits outside both trees.

Trust the operator, adapter, system runtime and immutable reviewed launch
inputs. Verify the packet against the committed trial before staging it.
Every ancestor must belong to root or the operator and deny group and
other writes, except that sticky /tmp may be writable.
Record the launcher, runtime, builds and live test in the private isolation
log whose digest the adapter appends. This is same-host broker isolation,
not independent-host evidence, model verification or resource accounting.
"""

import argparse
import os
import re
import stat
import sys
from pathlib import Path

if __name__ == "__main__":
    sys.path.insert(0, str(Path(__file__).resolve().parent))
import tool_capture_v3 as broker

BWRAP = "/usr/bin/bwrap"
PYTHON = "/usr/bin/python3"
BRIDGE = Path(__file__).with_name("tool_capture_v3.py").absolute()


def require(condition):
    if not condition:
        raise ValueError("invalid broker launch")


def checked_path(path, *, staging=False):
    require(path.is_absolute() and path.resolve(strict=True) == path)
    info = path.lstat()
    if staging:
        require(stat.S_ISDIR(info.st_mode) and info.st_uid == os.geteuid()
                and stat.S_IMODE(info.st_mode) == 0o700)
    else:
        require(stat.S_ISREG(info.st_mode) and info.st_uid in (0, os.geteuid())
                and not info.st_mode & 0o6022)
    # A directory owner can change its mode. Sticky /tmp is only a mode exception.
    for parent in path.parents:
        info = parent.lstat()
        require(stat.S_ISDIR(info.st_mode) and info.st_uid in (0, os.geteuid()))
        require(not info.st_mode & 0o022 or (parent == Path("/tmp") and info.st_mode & stat.S_ISVTX))


def command(cli, packet, output, model_session, isolation_log_sha256):
    broker.validate_adapter(model_session, isolation_log_sha256)
    for path in (cli, packet, BRIDGE):
        checked_path(path)
    checked_path(output.parent.parent, staging=True)
    require(cli.name == "geox" and os.access(cli, os.X_OK))
    public = broker.load(packet)
    key = public["session"]
    require(re.fullmatch("[0-9a-f]{32}", key)
            and packet.name == output.name == key + ".json" and output.parent.name == key)
    require(public["protocol"] == broker.VERSION and public["broker"] == broker.file_hash(BRIDGE)
            and public["cli"] == broker.file_hash(cli))
    # Only tool_trial.packet's public projection belongs in the sandbox.
    fields = {"protocol", "session", "model", "cli", "broker", "task"}
    if "labels" in public["task"]:
        require(public.keys() == fields and public["task"].keys() == {"prompt", "labels"})
    else:
        require(public.keys() == fields | {"manifest"}
                and public["task"].keys() == {"prompt", "dataset", "schema", "zones"})
    require(public["model"] == {"model": "gpt-6.3-astra", "reasoning": "high"})

    output.parent.mkdir(mode=0o700)
    checked_path(output.parent, staging=True)
    require(not any(output.parent.iterdir()))
    # Bind just the interpreter and system library trees, not /usr/bin, the
    # evaluator checkout, another session, host /proc, /etc or any home.
    stdlib = f"/usr/lib/python{sys.version_info.major}.{sys.version_info.minor}"
    libs = "/usr/lib/" + sys.implementation._multiarch
    return [
        BWRAP, "--die-with-parent", "--new-session", "--clearenv",
        "--unshare-user", "--disable-userns", "--unshare-pid", "--unshare-net",
        "--unshare-ipc", "--unshare-uts", "--unshare-cgroup", "--cap-drop", "ALL",
        "--ro-bind", PYTHON, PYTHON, "--ro-bind", stdlib, stdlib,
        "--ro-bind", libs, libs, "--ro-bind", "/usr/lib64", "/usr/lib64",
        "--symlink", "usr/lib", "/lib", "--symlink", "usr/lib64", "/lib64",
        "--dev-bind", "/dev/null", "/dev/null",
        "--ro-bind", str(BRIDGE), "/bridge/tool_capture.py",
        "--ro-bind", str(cli), "/bridge/geox",
        "--ro-bind", str(packet), "/bridge/packet.json",
        "--bind", str(output.parent), "/receipt",
        "--perms", "0700", "--tmpfs", "/tmp", "--remount-ro", "/", "--chdir", "/tmp",
        "--", PYTHON, "-I", "-B", "/bridge/tool_capture.py",
        "/bridge/geox", "/bridge/packet.json", "/receipt/" + output.name,
        "--model-session", model_session, "--isolation-log-sha256", isolation_log_sha256,
    ]


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False,
                                     formatter_class=argparse.RawDescriptionHelpFormatter)
    for name in ("cli", "packet", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--model-session", required=True)
    parser.add_argument("--isolation-log-sha256", required=True)
    args = parser.parse_args()
    os.umask(0o077)
    try:
        require(sys.platform == "linux" and os.geteuid() != 0 and sys.flags.isolated
                and sys.dont_write_bytecode and sys.executable == PYTHON)
        argv = command(**vars(args))
        # Replace the adapter's child so --die-with-parent tracks the adapter.
        os.closerange(3, os.sysconf("SC_OPEN_MAX"))
        os.execve(BWRAP, argv, {})
    except (OSError, ValueError, TypeError, KeyError, AttributeError, RecursionError, RuntimeError):
        raise SystemExit("isolated broker unavailable or invalid session inputs") from None


if __name__ == "__main__":
    main()
