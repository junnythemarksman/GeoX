"""Reproduce the source data manifest or Linux license appendices offline."""

import argparse
from collections import defaultdict
import hashlib
import json
import os
from pathlib import Path
import re
import tarfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"
DOC = ROOT / "docs/evidence"
DUCKDB = "8d78114e90a53823803660bf821f6073ac87da8c"
DUCKDB_SHA256 = "09b5c7757b41427da38f001d80fb51726deffe9367cff92ac92210d8bbeb7dbe"
SYSTEM_NOTICES = {
    "/usr/share/common-licenses/LGPL-2.1":
        "dc626520dcd53a22f727af3ee42c770e56c97a64fe3adb063799d8ab032fe551",
    "/usr/share/doc/libgeos-c1t64/copyright":
        "00e1b4c64a10782fdc36454904405d55c617650be5382e0fec4261281949cf08",
    "/usr/share/doc/libgeos3.12.1t64/copyright":
        "00e1b4c64a10782fdc36454904405d55c617650be5382e0fec4261281949cf08",
}


def is_notice(member):
    return member.isfile() and re.match(r"(?i)(license|notice|copyright|copying)", Path(member.name).name)


def assets():
    # Include data and results in the public examples and reference suites.
    # Never recurse into the checkout, local evaluator state or build caches.
    paths = []
    for pattern in ("examples/*/*", "fixtures/*/*", "benchmarks/*",
                    "benchmarks/results/*", "evals/agents/*", "worker/src/input/crs/*"):
        paths.extend(p for p in ROOT.glob(pattern)
                     if p.suffix.lower() in (".json", ".png", ".parquet", ".csv"))
    for path in sorted(paths):
        if path.resolve(strict=True) != path or not path.is_file():
            raise ValueError("source data must be regular files")
        with path.open("rb") as source:
            digest = hashlib.file_digest(source, "sha256").hexdigest()
        print(f"{digest}  {path.relative_to(ROOT)}")


def package_texts(cache, package, checksum):
    """Read only regular notice files from a lockfile-verified registry archive."""
    stem = f"{package['name']}-{package['version']}"
    for path in sorted(cache.glob(f"*/{stem}.crate")):
        with path.open("rb") as source:
            if hashlib.file_digest(source, "sha256").hexdigest() != checksum:
                continue
            source.seek(0)
            with tarfile.open(fileobj=source) as archive:
                manifest = archive.extractfile(f"{stem}/Cargo.toml")
                metadata = tomllib.loads(manifest.read().decode())["package"]
                if any(metadata[key] != package[key] for key in ("name", "version", "license")):
                    raise ValueError(f"review the package metadata for {stem}")
                for member in archive:
                    if is_notice(member):
                        yield member.name, archive.extractfile(member).read()
                return
    raise ValueError(f"missing checksum-matched Cargo archive for {stem}")


def cargo():
    cache = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry/cache"
    inventory = json.loads((DOC / "cargo-inventory-linux-x86_64.json").read_bytes())
    lock = (ROOT / "Cargo.lock").read_bytes()
    if hashlib.sha256(lock).hexdigest() != inventory["cargo_lock_sha256"]:
        raise ValueError("refresh the Linux Cargo inventory before assembling licenses")
    checksums = {(p["name"], p["version"]): p["checksum"]
                 for p in tomllib.loads(lock.decode())["package"] if p.get("source") == REGISTRY}
    groups = defaultdict(list)
    for package in inventory["packages"]:
        if package["workspace"]:
            continue
        key = (package["name"], package["version"])
        if package["source"] != REGISTRY or key not in checksums:
            raise ValueError(f"review the source of {key}")
        files = list(package_texts(cache, package, checksums[key]))
        if not files:
            raise ValueError(f"review missing license files for {key}")
        for name, data in files:
            groups[data].append(name)
    print("""# GeoX Linux x86-64 Cargo license files

Generated offline with `python3 scripts/release-notices.py`. The
[package inventory](cargo-inventory-linux-x86_64.json) records the declared
license expressions, including build dependencies. Each group lists identical
files by package, version and path. SHA-256 covers the original bytes. Display
uses LF line endings and omits trailing spaces. See the
[additional notices](third-party-notice-draft.md) for file-level credits,
native code and gaps. The nested varint license covers that component of
polars-parquet-format. The archive does not include a top-level license file.
This appendix does not identify which components appear in an executable.""")
    display(groups)


def native(path):
    groups = defaultdict(list)
    with path.open("rb") as source:
        if hashlib.file_digest(source, "sha256").hexdigest() != DUCKDB_SHA256:
            raise ValueError("expected the pinned DuckDB 2.0.1 source archive")
        source.seek(0)
        with tarfile.open(fileobj=source, mode="r|gz") as archive:
            for member in archive:
                name = member.name.removeprefix(f"duckdb-{DUCKDB}/")
                if is_notice(member) and (name == "LICENSE" or name.startswith(("src/", "third_party/"))):
                    groups[archive.extractfile(member).read()].append(f"duckdb/{name}")
    for name, checksum in SYSTEM_NOTICES.items():
        data = Path(name).read_bytes()
        if hashlib.sha256(data).hexdigest() != checksum:
            raise ValueError(f"review the license file {name}")
        groups[data].append(name)
    print(f"""# GeoX Linux x86-64 native library license files

DuckDB 2.0.1 uses the [upstream source archive](https://codeload.github.com/duckdb/duckdb/tar.gz/{DUCKDB})
with SHA-256 `{DUCKDB_SHA256}`.
Entries cover the root license and license, copyright, notice and copying
files in `src/` and `third_party/`. They can include unused components.
Benchmark, test data, tool and TPCH generator licenses are outside this
selection. The source archive alone cannot establish what was built.
See the [supplementary notices](third-party-notice-draft.md) for Apache
Thrift and Parquet credits. Generated Unicode data and source headers need
separate review.

The optional system GEOS runtime is loaded from Ubuntu 24.04 and remains
outside the installation. This appendix includes LGPL 2.1 and the package
credits for `libgeos-c1t64` and `libgeos3.12.1t64` 3.12.1-3build1.
SHA-256 covers original bytes. Display uses LF line endings and omits trailing
spaces. Recreate with `python3 scripts/release-notices.py --native ARCHIVE` on
the matching host.""")
    display(groups)


def display(groups):
    for data, filenames in sorted(groups.items(), key=lambda group: min(group[1])):
        print(f"\n## SHA-256 `{hashlib.sha256(data).hexdigest()}`\n")
        for name in sorted(filenames):
            print(f"- `{name}`")
        print("\n````text")
        print("\n".join(line.rstrip() for line in data.decode().splitlines()))
        print("````")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--assets", action="store_true", help="emit source data checksums")
    mode.add_argument("--native", type=Path, metavar="ARCHIVE", help="use pinned DuckDB source and system GEOS notices")
    args = parser.parse_args()
    if args.assets:
        assets()
    elif args.native:
        native(args.native)
    else:
        cargo()
