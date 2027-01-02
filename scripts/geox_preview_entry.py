#!/usr/bin/python3 -I
"""Installed trusted-local GeoX entry point, linked from bin/geox.

Only known static commands can exec the private CLI directly. Execution uses
the installed supervisor's Python API so no CLI argument can set a supervisor
option. Exit 125 means a job was unavailable or completion is uncertain.
Report delivery may have stopped after a partial write. Discard any report
on 125 and check for a committed output file before retrying.
"""

import json
import os
from pathlib import Path
import select
import signal
import subprocess
import sys
from types import SimpleNamespace

STATIC = {"--help", "-h", "--version", "-V", "agent", "docs", "fmt", "check", "plan"}
MAX_DEVICE_BYTES = 1 << 30


class UsageError(Exception):
    pass


def parse_job(mode, args, operands):
    """Mirror src/cli.rs file_and_option after splitting at the first --."""
    option = "--output" if mode == "run" else "--limit"
    if option not in args:
        raise UsageError(f"`{mode}` needs `{option}`.")
    at = args.index(option)
    if at + 1 == len(args) or args[at + 1].startswith("-"):
        raise UsageError(f"`{option}` needs a value.")
    value = args[at + 1]
    files = args[:at] + args[at + 2:]
    if any(word.startswith("-") for word in files) or len(files) + len(operands) != 1:
        raise UsageError(f"Use `{mode}` with one source file and one `{option}` option.")
    source = (files or operands)[0]
    # The supervisor rebuilds a flag-bearing command. Keep a literal -name
    # after -- a file even when it is spelled --json or --output.
    if source.startswith("-"):
        source = "./" + source
    output = value if mode == "run" else None
    for path in (source, output):
        if path is not None and (not path or path.startswith("/") or ".." in Path(path).parts):
            raise UsageError("Source and output must be relative project paths without `..`.")
    limit = None
    if mode == "preview":
        digits = value.lstrip("0")
        if not (digits.isascii() and digits.isdigit() and len(digits) <= 20 and int(digits) < 2**64):
            raise UsageError("`--limit` needs a positive 64-bit unsigned integer.")
        limit = int(digits)
    return SimpleNamespace(mode=mode, source=source, output=output, limit=limit)


def diagnostic_line(fd, message):
    """Best effort before the supervisor is available. Preserve the exit code."""
    # These fixed messages fit in a single atomic pipe write. Avoid buffered
    # retries at interpreter shutdown and leave the caller's fd flags alone.
    data = (message + "\n").encode()
    try:
        if len(data) <= select.PIPE_BUF and select.select([], [fd], [], 0)[1]:
            os.write(fd, data)
    except OSError:
        pass


def usage(message, as_json):
    if as_json:
        diagnostic = dict(code="GX-CLI-001", severity="error", phase="cli", message=message,
                          span=None, expected=None, actual=None, hint=None, fixes=[])
        diagnostic_line(1, json.dumps(dict(schema_version=1, ok=False, diagnostics=[diagnostic])))
    else:
        diagnostic_line(2, f"error[GX-CLI-001]: {message}")
    return 2


def installed_file(path):
    if path.resolve(strict=True) != path or not path.is_file():
        raise OSError("missing or linked installation file")
    return path


def main(argv):
    end = argv.index("--") if "--" in argv else len(argv)
    as_json = "--json" in argv[:end]
    words = [arg for arg in argv[:end] if arg != "--json"]
    try:
        private = Path(__file__).resolve(strict=True).parent
        if not words:
            raise UsageError("No command was given. Run `geox --help` for usage.")
        mode = words[0]
        if mode in STATIC:
            cli = installed_file(private / "geox")
            os.execv(cli, [str(cli), *argv])
        if mode not in ("run", "preview"):
            raise UsageError("Unsupported command. Run `geox --help` for usage.")
        if any(os.fsencode(arg) != arg.encode("utf-8") for arg in argv):
            raise UsageError("Every argument must be valid UTF-8.")
        options = parse_job(mode, words[1:], argv[end + 1:])
        options.report_format = "json" if as_json else "text"
        options.project = Path.cwd()
        options.max_bytes = MAX_DEVICE_BYTES
        options.geox = private / "geox"
        options.libduckdb = private.parents[1] / "lib/libduckdb.so"
        installed_file(private / "geox_bounded.py")
        installed_file(private / "volume_preflight.py")
        sys.path.insert(0, str(private))
        from geox_bounded import interrupted, launch, warn, write_report
    except UsageError as error:
        return usage(str(error), as_json)
    except UnicodeError:
        return usage("Every argument must be valid UTF-8.", as_json)
    except (OSError, RuntimeError, ImportError, SyntaxError):
        diagnostic_line(2, "GeoX installation or project unavailable. Check the installed files and cwd.")
        return 125

    try:
        signal.signal(signal.SIGTERM, interrupted)
        signal.signal(signal.SIGHUP, interrupted)
        code, data = launch(options)
        # The service validates and renders the report within its memory limit.
        write_report(data, fd=2 if code and not as_json else 1)
        return code
    except (KeyboardInterrupt, ValueError, RuntimeError, OSError, subprocess.SubprocessError,
            ImportError, SyntaxError):
        warn("Bounded job unavailable or incomplete. Check for a committed file.")
        return 125


if __name__ == "__main__":
    sys.dont_write_bytecode = True
    sys.exit(main(sys.argv[1:]))
