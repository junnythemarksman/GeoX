# M4 Linux installation evidence

## Fresh hosted VMs

[GitHub Actions run 53112955626](https://github.com/junnythemarksman/GeoX/actions/runs/53112955626)
passed both Linux x86-64 jobs at commit
`51163c47e80cd263b77a7df8066fd2fb6016e33d`. The
[workflow at that revision](https://github.com/junnythemarksman/GeoX/blob/51163c47e80cd263b77a7df8066fd2fb6016e33d/.github/workflows/ci.yml)
used standard `ubuntu-24.04` runners. [GitHub provisions a new VM for each
such job](https://docs.github.com/en/actions/concepts/runners/github-hosted-runners)
with a preinstalled toolset. Both jobs passed dependency preparation and
offline verification. The [install job log](https://github.com/junnythemarksman/GeoX/actions/runs/53112955626/job/164470761887)
records image `20261129.29.1`, Linux `7.0.0-1020-azure`, Python 3.12.3,
Rust 1.95.0 and successful DuckDB 2.0.1 verification on 2027-01-01.
The [install suite](https://github.com/junnythemarksman/GeoX/blob/51163c47e80cd263b77a7df8066fd2fb6016e33d/scripts/ci-linux.sh)
built both binaries, ran the installed first-run fixture and checked the GEOS
join. This evidence applies to that commit and runner image only.

## Isolated working-tree check

The local check passed on Ubuntu 24.04.5 (recorded 2027-01-01 08:48 UTC),
x86-64, WSL2 kernel `6.18.58.1-microsoft-standard-WSL2`, Bubblewrap 0.9.0
and Rust 1.95.0. The working tree included the new LICENSE and installer
changes on top of the commit above. The input file manifest SHA-256 was
`d5f6c2cddcd33d01f961742ec69ac3dc3b436a55dfbece0f3b03cf941fbb2ed3`.
This identifies the copied source files at the time of the check. It excludes
the test script, file modes, external dependencies and system tools. Later
edits need a new run. A separate integration replay at 08:52 UTC passed with
the same input manifest digest.

To repeat from a trusted Git checkout, use the [Linux prerequisites](install-linux.md)
including GEOS and the pinned DuckDB library. This additional check uses Ubuntu
24.04's Python 3.12, GCC, Bash, GNU utilities and Bubblewrap with unprivileged
user namespaces. Cache all locked crates during network preparation with
`cargo fetch --locked` because Cargo vendoring includes other targets.

```sh
scripts/test-clean-host.sh
```

The [script](../scripts/test-clean-host.sh) hashes the sorted list of SHA-256
digests and relative paths of the copied regular files. It uses working copies
of the selected inputs, including tracked first-run fixtures. It creates two
disposable filesystems with separate home directories and cleared environments.

1. The release installer builds offline using a read-only source snapshot,
   vendored crates, the pinned Rust toolchain and verified DuckDB. It runs its
   full smoke suite with GEOS enabled. The test requires the installed
   checksum manifest to list `share/geox/LICENSE` with the source license's
   SHA-256 digest. [Third-party notices](m4-rights-review.md) remain open.
2. A second process mounts the installation read-only at its fixed path.
   It verifies checksums, version output, H3 help and the installed CSV and
   Parquet acceptance suite. It has only the listed system runtime files and
   test tools, without the checkout, compiler, dependency caches or GEOS.

Both processes share the host kernel, network namespace and read-only cgroup
view. The build mounts the host's `/usr` read-only. This check uses cached
dependencies and does not test downloads or a new OS installation.

## Release candidate

Repeat hosted CI at the candidate commit. For independent stock Ubuntu evidence,
start a fresh Ubuntu 24.04 x86-64 VM with no restored build or dependency
caches. Follow [the installation guide](install-linux.md) from preparation
through the installed quickstart, including the GEOS profile. Record the image,
kernel, architecture, commit, tool versions, checksum result and fixture output.
Keep any extra setup steps or failures with the record so the instructions
can be corrected and tried again on a fresh VM.
