"""Read-only Linux preflight for a separately provisioned ext4 project volume.

Use the absolute mountpoint and an explicit maximum device size in bytes.
Exit 0 means the current mount and capacity look plausible. This is a snapshot,
not an enforcement check. It assumes trusted procfs/sysfs, stable provisioning
with an internal journal, and no concurrent mount changes or volume resizing.
It cannot establish exclusive use, constrain other writes or measure cumulative
I/O. A supervisor must also verify the actual job namespace and descriptors.
"""

import argparse
import json
import os
from pathlib import Path
import re


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def mount_id(fd):
    data = Path(f"/proc/self/fdinfo/{fd}").read_bytes()
    lines = [line for line in data.split(b"\n") if line.startswith(b"mnt_id:")]
    require(data.endswith(b"\n") and len(lines) == 1, "invalid_mount_id")
    match = re.fullmatch(rb"mnt_id:[ \t]+([0-9]+)", lines[0])
    require(match, "invalid_mount_id")
    return match[1]


def check_mount(records, directory, identity, device):
    # Linux mountinfo escapes space, tab, newline and backslash in mount paths.
    target = re.sub(rb"[ \t\n\\]", lambda m: b"\\%03o" % m[0][0], os.fsencode(directory))
    found = False
    for record in records:
        require(record.endswith(b"\n") and b"\n" not in record[:-1], "invalid_mountinfo")
        left, separator, right = record[:-1].partition(b" - ")
        fields, fs = left.split(b" "), right.split(b" ")
        require(separator and len(fields) >= 6 and len(fs) == 3 and all(fields) and all(fs)
                and fields[0].isdigit() and fields[1].isdigit()
                and re.fullmatch(rb"[0-9]+:[0-9]+", fields[2]), "invalid_mountinfo")
        path = fields[4]
        require(not path.startswith(target + b"/"), "nested_mount")
        if fields[0] == identity:
            require(not found and fields[2] == device and path == target and fields[3] == b"/",
                    "not_volume_root")
            require(fs[0] == b"ext4", "requires_ext4")
            for options in (fields[5], fs[2]):
                flags = options.split(b",")
                require(b"rw" in flags and b"ro" not in flags and all(flags), "read_only")
            found = True
        else:
            require(path != target and fields[2] != device, "stacked_or_aliased_mount")
    require(found, "mount_not_visible")


def device_bytes(device):
    # sysfs always reports 512-byte sectors, independent of logical block size.
    raw = Path("/sys/dev/block", device.decode("ascii"), "size").read_bytes()
    require(re.fullmatch(rb"[1-9][0-9]{0,19}\n", raw), "invalid_device_size")
    return int(raw) * 512


def inspect_volume(fd, directory, max_bytes):
    """Check a pinned directory in this namespace. Raise OSError or ValueError on failure."""
    require(type(max_bytes) is int and 0 < max_bytes < 2**64, "invalid_limit")
    path = os.fsencode(directory)
    require(path.startswith(b"/") and path != b"/" and
            os.readlink(os.fsencode(f"/proc/self/fd/{fd}")) == path, "requires_absolute_mountpoint")
    dev = os.fstat(fd).st_dev
    device = f"{os.major(dev)}:{os.minor(dev)}".encode()
    identity = mount_id(fd)
    with open("/proc/self/mountinfo", "rb") as records:
        check_mount(records, path, identity, device)
    vfs = os.fstatvfs(fd)
    require(not vfs.f_flag & os.ST_RDONLY, "read_only")
    # f_blocks can exclude metadata or reflect a project quota. Check the
    # underlying device too. Neither free nor currently available space is a cap.
    capacity = vfs.f_blocks * vfs.f_frsize
    size = device_bytes(device)
    require(0 < capacity <= size, "inconsistent_capacity")
    require(size <= max_bytes, "device_over_limit")
    return dict(device=device.decode(), device_bytes=size, filesystem_bytes=capacity)


def preflight(directory, max_bytes):
    report = dict(preflight="blocked", enforcement="unverified", max_bytes=max_bytes)
    try:
        fd = os.open(directory, os.O_DIRECTORY | os.O_NOFOLLOW | os.O_PATH)
        try:
            report.update(inspect_volume(fd, directory, max_bytes))
        finally:
            os.close(fd)
    except OSError:
        report["issue"] = "unavailable"
    except ValueError as error:
        report["issue"] = str(error)
    else:
        report["preflight"] = "plausible"
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory")
    parser.add_argument("--max-bytes", required=True, type=int)
    args = parser.parse_args()
    result = preflight(args.directory, args.max_bytes)
    print(json.dumps(result, sort_keys=True))
    raise SystemExit(int(result["preflight"] != "plausible"))
