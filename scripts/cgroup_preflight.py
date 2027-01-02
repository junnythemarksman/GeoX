"""Read-only Linux preflight for a trusted, delegated cgroup v2 parent.

Pass the directory in which a supervisor would create fresh job children.
Exit 0 means the parent looks plausible with controllers already enabled.
Exit 1 means blocked or inconclusive. Neither result verifies delegation,
child creation, process migration, ancestor limits, headroom, enforcement,
cleanup or storage quotas. cpu.max describes bandwidth, not total CPU time.
"""

import argparse
import json
import os
import re
import stat

REQUIRED = {"cpu", "memory", "pids"}
CONTROLLERS = ("cgroup.controllers", "cgroup.subtree_control")
LIMITS = ("cpu.max", "memory.max", "memory.swap.max", "pids.max",
          "cgroup.max.depth", "cgroup.max.descendants")


def is_cgroup2(device):
    # Match the open directory's filesystem, independent of bind mount paths.
    number = f"{os.major(device)}:{os.minor(device)}".encode()
    with open("/proc/self/mountinfo", "rb") as mounts:
        for line in mounts:
            left, _, right = line.partition(b" - ")
            if left.split()[2:3] == [number] and right.split()[:1] == [b"cgroup2"]:
                return True
    return False


def parse(name, data):
    if len(data) > 4096:
        raise ValueError
    value = data.decode("ascii").removesuffix("\n")
    if name in CONTROLLERS:
        names = value.split(" ") if value else []
        if len(names) != len(set(names)) or any(not re.fullmatch("[a-z][a-z_]*", n) for n in names):
            raise ValueError
        return names
    if name == "cgroup.type":
        if value not in ("domain", "domain threaded", "domain invalid", "threaded"):
            raise ValueError
        return value
    pattern = r"(?:max|[1-9][0-9]*) [1-9][0-9]*" if name == "cpu.max" else r"max|0|[1-9][0-9]*"
    if not re.fullmatch(pattern, value) or any(
            field != "max" and int(field) >= 2**64 for field in value.split()):
        raise ValueError
    return value


def inspect_parent(fd, report):
    issues = report["issues"]
    device = os.fstat(fd).st_dev
    if not is_cgroup2(device):
        issues["filesystem"] = "cgroup2_not_identified"
        return
    if os.fstatvfs(fd).f_flag & os.ST_RDONLY:
        issues["mount"] = "read_only"

    # The delegate needs access to delegation files. Parent limits themselves
    # belong to the delegator and can be read-only.
    readbacks = report["parent_readbacks"]
    writable = report["write_access"]
    for name in (".", "cgroup.procs", "cgroup.threads", "cgroup.type", *CONTROLLERS, *LIMITS):
        try:
            if name != ".":
                info = os.stat(name, dir_fd=fd, follow_symlinks=False)
                if not stat.S_ISREG(info.st_mode) or info.st_dev != device:
                    raise ValueError
            if name in (".", "cgroup.procs", "cgroup.threads", "cgroup.subtree_control"):
                mode = os.W_OK | (os.X_OK if name == "." else 0)
                writable[name] = os.access(name, mode, dir_fd=fd, effective_ids=True,
                                           follow_symlinks=False)
                if not writable[name]:
                    # subtree_control also has independent readback checks.
                    key = name + ".write_access" if name in CONTROLLERS else name
                    issues[key] = "no_write_access"
            if name in (".", "cgroup.procs", "cgroup.threads"):
                continue  # Never collect process or thread IDs.
            flags = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK
            with os.fdopen(os.open(name, flags, dir_fd=fd), "rb") as stream:
                value = parse(name, stream.read(4097))
            readbacks[name] = value
            if name in CONTROLLERS and REQUIRED.difference(value):
                issues[name] = {"missing_controllers": sorted(REQUIRED.difference(value))}
            elif name == "cgroup.type" and value != "domain":
                issues[name] = "requires_domain"
            elif value == "0" and name != "memory.swap.max":
                issues[name] = "zero_capacity"
        except FileNotFoundError:
            issues[name] = "missing"
        except OSError:
            issues[name] = "unreadable"
        except ValueError:
            issues[name] = "malformed"


def preflight(directory):
    report = dict(enforcement="unverified", storage_quota="unverified",
                  parent_readbacks={}, write_access={}, issues={})
    try:
        fd = os.open(directory, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    except FileNotFoundError:
        report["issues"]["directory"] = "missing"
    except OSError:
        report["issues"]["directory"] = "unreadable_or_not_directory"
    else:
        try:
            inspect_parent(fd, report)
        except OSError:
            report["issues"]["filesystem"] = "unreadable"
        finally:
            os.close(fd)
    report["preflight"] = "blocked" if report["issues"] else "plausible"
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory")
    result = preflight(parser.parse_args().directory)
    print(json.dumps(result, sort_keys=True))
    raise SystemExit(int(bool(result["issues"])))
