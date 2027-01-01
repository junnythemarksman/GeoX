# M4 fresh Ubuntu installation on Hyper-V

This is a test procedure, not a completed gate decision. Run it in a newly
installed **Ubuntu 26.04 x86-64** guest on a user-managed Hyper-V VM. A fresh
VM is useful evidence for that guest profile; it does not establish support
for other Linux versions, CPUs or hypervisors. GeoX requires Linux 6.3 or
newer, Landlock ABI 3 or newer, seccomp, cgroup v2, procfs and output on a
filesystem supporting `O_TMPFILE`. The executable tests determine whether
the actual guest meets those requirements.

Use a new guest and an ext4 filesystem rather than a Windows shared folder.
Record the VM generation, Ubuntu image and Hyper-V host version separately.
The guest needs network access for package, Rust and pinned dependency setup;
the verification jobs themselves run Cargo offline. Do not put secrets in
the repository or the test logs.

## Prepare the guest

Install Git, the compiler and the Ubuntu 26.04 GEOS and reference packages:

```sh
sudo apt update
sudo apt install -y --no-install-recommends \
  build-essential ca-certificates curl git libgeos-c1t64 util-linux \
  proj-bin python3-venv python3-gdal python3-jsonschema python3-mpmath
```

Ubuntu 26.04 supplies GEOS 3.14, while the current worker and CI scripts
require GEOS 3.12.1 at specific system paths. The pinned PyArrow wheel also
targets Python 3.12, while Ubuntu 26.04 uses Python 3.14. Installing the
packages above does not yet make the verification jobs compatible with this
guest. Update and validate these dependencies before using their results as
M4 evidence.

Install Rust with [rustup](https://rustup.rs/) as the ordinary guest user,
then open a new terminal. Do not run GeoX or its build as root. Retrieve the
repository into a new directory, then check out the intended release candidate.
The commands below select the remote `main` head and print its full immutable
ID. Compare it with the candidate before proceeding; a different revision does
not verify that candidate. If the candidate is not the main head, check out its
full commit ID instead. The changes in an uncommitted working tree cannot be
tested by cloning the remote.

```sh
git clone https://github.com/junnythemarksman/GeoX.git
cd GeoX
git checkout --detach origin/main
git rev-parse HEAD
git status --short
rustup show active-toolchain
cargo fetch --locked --target x86_64-unknown-linux-gnu
scripts/setup-duckdb.sh
python3 -m venv --system-site-packages "$HOME/geox-ci-venv"
"$HOME/geox-ci-venv/bin/python3" -m pip install --only-binary=:all: \
  --require-hashes -r scripts/ci-requirements.txt
```

The checkout must be clean. Keep the output of dependency preparation if it
fails. The library setup verifies pinned archive and library hashes. See
[Linux CI](ci.md) and [installation](install-linux.md) for prerequisites.

## Run and retain evidence

The following Bash subshell runs the install job only if the test job passes.
The `pipefail` setting prevents `tee` from hiding a failed test. It writes
logs under the guest user's home and prints their location. The CI jobs use
temporary build directories and remove them on normal exit.

```bash
(
  set -eo pipefail
  results=$(mktemp -d "$HOME/geox-hyperv-results.XXXXXXXX")
  echo "Results: $results"
  {
    date -u
    uname -a
    cat /etc/os-release
    git rev-parse HEAD
    git status --short
    rustc --version
    cargo --version
    dpkg-query -W build-essential libgeos-c1t64 proj-bin python3-gdal
  } | tee "$results/machine.txt"
  export PATH="$HOME/geox-ci-venv/bin:$PATH"
  scripts/ci-linux.sh test 2>&1 | tee "$results/test.log"
  scripts/ci-linux.sh install 2>&1 | tee "$results/install.log"
  echo "Both jobs passed. Results: $results"
)
```

For an additional persistent install, use a **new** prefix:

```sh
python3 scripts/install-linux.py --with-geos "$HOME/geox-preview"
(cd "$HOME/geox-preview" && sha256sum --check --quiet SHA256SUMS && \
  bin/geox --version --json && bin/geox docs show h3 && \
  python3 -I share/geox/fixtures/first-run/acceptance.py "$HOME/geox-preview/bin/geox")
```

Record pass or failure for each command, the commit, UTC date, the fresh
guest image and host/guest configuration. Preserve the complete logs for
review, including failures. Review them for local paths and other private
information before sharing. A passed installation is one part of the gate;
the [M4 readiness record](m4-progress.md) tracks the remaining decisions.
