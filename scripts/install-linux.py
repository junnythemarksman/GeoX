"""Build and smoke-test a fresh, fixed-prefix Locyx installation offline."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]
TARGET = "x86_64-unknown-linux-gnu"
SKILL = "skills/geox/SKILL.md"
RUNTIME_NOTICES_SHA256 = "246c94ee80e0dcdf733bbd5837a7cf8fe6852c7545627c4c3f564c81a844e261"
# Do not collect unrelated local data or prior output from a fixture directory.
FIXTURES = """
    README.md acceptance.py geox.toml main.geox expected.json
    pings.csv pings.parquet reordered.csv multi-cell.csv multi-cell.parquet
    multi-cell.expected.json duplicate-header.csv invalid-coordinate.csv
    invalid-coordinate.parquet invalid-resolution.geox invalid-syntax.geox
    nullable-input.geox unknown-field.geox
""".split()


def build(prefix, library, bounded=True):
    if not library.is_file():
        raise RuntimeError(f"expected a regular DuckDB library file at {library}")
    lib = prefix / "lib"
    lib.mkdir()
    pinned = lib / "libduckdb.so"
    shutil.copyfile(library, pinned)
    subprocess.run([ROOT / "scripts/setup-duckdb.sh", "--verify", pinned], check=True)

    rust = tomllib.loads((ROOT / "rust-toolchain.toml").read_text())["toolchain"]["channel"]
    # Cargo's offline flag alone does not prevent the rustup proxy fetching a toolchain.
    env = dict(os.environ, GEOX_DUCKDB_LIB_DIR=str(lib), RUSTUP_TOOLCHAIN=rust,
               RUSTUP_AUTO_INSTALL="0", RUSTC="rustc", RUSTC_WRAPPER="")
    for variable in ("DUCKDB_LIB_DIR", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS"):
        env.pop(variable, None)
    if subprocess.check_output(["rustc", "-V"], cwd=ROOT, env=env, text=True).split()[1] != rust:
        raise RuntimeError(f"expected rustc {rust}")
    with tempfile.TemporaryDirectory(prefix="geox-build-") as target:
        env["CARGO_TARGET_DIR"] = target
        subprocess.run(
            ["cargo", "build", "--locked", "--offline", "--release", "--target", TARGET,
             "-p", "geox", "-p", "geox-worker"],
            cwd=ROOT, env=env, check=True,
        )
        binary_dir = prefix / "libexec/geox" if bounded else prefix / "bin"
        binary_dir.mkdir(parents=True)
        for name in ("geox", "geox-worker"):
            shutil.copy(Path(target) / TARGET / "release" / name, binary_dir / name)
    if bounded:
        # The supported entry point always supervises execution commands.
        # The engine remains private to this trusted-local installation.
        for name in ("geox_preview_entry.py", "geox_trusted.py", "geox_bounded.py",
                     "check_trusted_launcher.py", "check_aggregate_parent.py", "volume_preflight.py"):
            shutil.copyfile(ROOT / "scripts" / name, binary_dir / name)
        entry = binary_dir / "geox_preview_entry.py"
        entry.chmod(0o755)
        (prefix / "bin").mkdir()
        (prefix / "bin/geox").symlink_to("../libexec/geox/geox_preview_entry.py")
        (prefix / "bin/locyx").symlink_to("../libexec/geox/geox_preview_entry.py")
    else:
        # Preserve the existing engine and worker names for old projects while
        # making the new product name available to developer installations.
        (prefix / "bin/locyx").symlink_to("geox")


def install_reference(share):
    files = [
        SKILL, "LICENSE", "Cargo.lock", "rust-toolchain.toml", "docs/worker-lockdown.md",
        "docs/numerical-area.md", "docs/install-linux.md", "spec/grammar.ebnf",
        "THIRD_PARTY_NOTICES.md", "docs/evidence/source-notice-draft.md",
        "docs/evidence/third-party-notice-draft.md", "docs/evidence/LICENSES-cargo.md",
        "docs/evidence/LICENSES-native.md", "docs/evidence/cargo-inventory-linux-x86_64.json",
        *(f"fixtures/first-run/{name}" for name in FIXTURES),
        *(p.relative_to(ROOT) for p in (ROOT / "spec").glob("*.md")),
        *(p.relative_to(ROOT) for p in (ROOT / "spec/schemas").glob("*.json")),
    ]
    for name in files:
        dest = share / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(ROOT / name, dest)
    # Use the reviewed list only, even when other local material is present.
    notices = Path("docs/runtime-notices")
    (share / notices).mkdir()
    manifest = notices / "SHA256SUMS"
    shutil.copyfile(ROOT / manifest, share / manifest)
    data = (share / manifest).read_bytes()
    if hashlib.sha256(data).hexdigest() != RUNTIME_NOTICES_SHA256:
        raise RuntimeError("runtime notice manifest differs from the reviewed version")
    for line in data.decode("ascii").splitlines():
        digest, name = line.split("  ", 1)
        if not name or Path(name).name != name or name == "..":
            raise RuntimeError("invalid runtime notice path")
        dest = share / notices / name
        shutil.copyfile(ROOT / notices / name, dest)
        if hashlib.sha256(dest.read_bytes()).hexdigest() != digest:
            raise RuntimeError(f"runtime notice checksum mismatch for {name}")


def verify_skill(share, versions, skill):
    markdown = (share / SKILL).read_text(encoding="utf-8")
    # Both JSON envelopes draw their versions from the CLI. Also check what
    # the installed guide actually tells its reader, including protocol pins.
    target = (
        f"compiler `{versions['compiler']}`, language `{versions['language']}`, "
        f"diagnostics version `{versions['diagnostics']}` and IR version `{versions['ir']}`"
    )
    if (skill["schema_version"] != 1 or skill["path"] != SKILL
            or skill["markdown"] != markdown or target not in " ".join(markdown.split())
            or any(skill[k] != versions[k] for k in ("compiler", "language"))):
        raise RuntimeError("installed skill does not match the CLI")


def smoke(prefix, share, with_geos, bounded=True):
    with tempfile.TemporaryDirectory(prefix="geox-smoke-") as tmp:
        home = Path(tmp)
        env = {"PATH": f"{prefix}/bin:/usr/bin:/bin", "HOME": tmp, "TMPDIR": tmp, "LANG": "C.UTF-8"}
        project = home / "example"
        shutil.copytree(share / "fixtures/first-run", project)

        engine = prefix / ("libexec/geox/geox" if bounded else "bin/geox")

        def geox(*args, status=0):
            result = subprocess.run(
                [engine, *args, "--json"], cwd=project, env=env, timeout=30,
                text=True, stdout=subprocess.PIPE,
            )
            if result.returncode != status:
                raise RuntimeError(f"{args} exited {result.returncode}: {result.stdout}")
            return json.loads(result.stdout)

        versions = geox("--version")["versions"]
        verify_skill(share, versions, geox("agent", "skill")["skill"])
        hits = geox("docs", "search", "resolution")["docs"]["results"]
        if ("h3" not in {hit["name"] for hit in hits}
                or geox("docs", "show", "h3")["docs"]["builtin"]["name"] != "h3"):
            raise RuntimeError("missing offline H3 documentation")
        geox("fmt", "--check", "main.geox")

        # Require the prefix library even when the original cache is still present.
        lib = prefix / "lib/libduckdb.so"
        hidden = lib.with_suffix(".disabled")
        lib.rename(hidden)
        try:
            failure = geox("preview", "main.geox", "--limit", "1", status=3)
            if failure["diagnostics"][0]["code"] != "GX-RUN-002":
                raise RuntimeError(f"unexpected missing library diagnostic: {failure}")
        finally:
            hidden.rename(lib)

        subprocess.run(
            [sys.executable, "-I", project / "acceptance.py", engine],
            cwd=home, env=env, check=True,
        )
        if with_geos:
            (project / "join.geox").write_text(
                'from pings\n'
                '|> filter is_present(lon) and is_present(lat)\n'
                '|> derive p = web_mercator(point(lon: lon, lat: lat))\n'
                '|> spatial_join zone = within(p, zones_3857("NE", '
                '"[[[0,0],[6000000,0],[6000000,6000000],[0,6000000],[0,0]]]"))\n'
                '|> summarize events = count() by zone\n'
            )
            preview = geox("preview", "join.geox", "--limit", "1")["preview"]
            if preview["rows"] != [{"zone": "NE", "events": 2}]:
                raise RuntimeError(f"unexpected GEOS join result: {preview}")
        if bounded:
            entry = prefix / "bin/locyx"
            subprocess.run(
                ["/usr/bin/python3", "-I", "-B", "-c",
                 "import sys; sys.path.insert(0, sys.argv[1]); "
                 "from geox_preview_entry import parse_job, usage_message; "
                 "from geox_bounded import observe, read_pipe, service_command, write_report; "
                 "from volume_preflight import inspect_volume; "
                 "from geox_trusted import main, client",
                 prefix / "libexec/geox"],
                cwd=project, env=env, timeout=30, check=True,
            )
            result = subprocess.run([entry, "--version", "--json"], cwd=project,
                                    env=env, timeout=30, capture_output=True)
            if result.returncode != 0 or json.loads(result.stdout)["versions"] != versions:
                raise RuntimeError("bounded entry point does not match the installed engine")
            # A normal temporary directory has no verified dedicated volume.
            # Never accept an unbounded fallback during installation.
            (project / "out").mkdir(exist_ok=True)
            for command in (["preview", "main.geox", "--limit", "1", "--json"],
                            ["run", "main.geox", "--output", "out/bounded.json", "--json"]):
                result = subprocess.run([entry, *command], cwd=project, env=env,
                                        timeout=30, capture_output=True)
                expected = b"Bounded job unavailable or incomplete. Check for a committed file.\n"
                if (result.returncode != 125 or result.stdout or result.stderr != expected
                        or (project / "out/bounded.json").exists()):
                    raise RuntimeError("bounded entry point failed to refuse unverified setup")
        (share / "versions.json").write_text(json.dumps(versions, indent=2) + "\n")


def checksums(prefix):
    files = sorted(p for p in prefix.rglob("*") if p.is_file())
    with (prefix / "SHA256SUMS").open("x") as sums:
        for path in files:
            with path.open("rb") as src:
                digest = hashlib.file_digest(src, "sha256").hexdigest()
            sums.write(f"{digest}  {path.relative_to(prefix)}\n")
    subprocess.run(["sha256sum", "--check", "--quiet", "SHA256SUMS"], cwd=prefix, check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("prefix", type=Path, help="new absolute directory under a trusted parent")
    parser.add_argument("--with-geos", action="store_true", help="also require the GEOS join smoke test")
    parser.add_argument("--developer-unbounded", action="store_true",
                        help="install the unsupervised developer CLI, not the bounded preview")
    args = parser.parse_args()
    if (platform.system(), platform.machine()) != ("Linux", "x86_64"):
        parser.error("only Linux x86-64 is supported")
    cache = Path(os.environ.get("GEOX_DUCKDB_LIB_DIR", ""))
    if not cache.is_absolute():
        parser.error("set GEOX_DUCKDB_LIB_DIR to the absolute directory from setup-duckdb.sh")
    if not args.prefix.is_absolute():
        parser.error("prefix must be absolute")
    # Path.resolve can collapse file/.. even where the kernel rejects it.
    if not args.prefix.parent.is_dir():
        parser.error("prefix parent must be an existing directory")
    # Preserve the final name so mkdir refuses even a dangling symlink.
    prefix = args.prefix.parent.resolve(strict=True) / args.prefix.name
    if any(c in str(prefix) for c in ":$\r\n"):
        parser.error("prefix contains a loader or build directive character")
    if (not args.developer_unbounded and len(prefix.parts) > 1
            and prefix.parts[1] in {"work", "tools", "proc", "sys", "dev", "bounded.py"}):
        parser.error("prefix conflicts with the bounded execution namespace")
    prefix.mkdir(mode=0o700)
    try:
        share = prefix / "share/geox"
        bounded = not args.developer_unbounded
        build(prefix, cache / "libduckdb.so", bounded)
        install_reference(share)
        smoke(prefix, share, args.with_geos, bounded)
        checksums(prefix)
    except BaseException:
        shutil.rmtree(prefix)
        raise
    print(f"Installed and verified Locyx in {prefix}")


if __name__ == "__main__":
    try:
        main()
    except (OSError, RuntimeError, subprocess.SubprocessError, ValueError) as error:
        sys.exit(f"install-linux: {error}")
