# M4 local Linux review at `13acc01`

On 2027-01-02 both `scripts/ci-linux.sh test` and `scripts/ci-linux.sh install`
passed offline on a prepared Ubuntu 24.04.5 x86-64 WSL2 host, using an export
of immutable commit `13acc016df12acd16e3768d05be37b41dbf5c2ae`. The export's
365 Git blobs and executable flags were checked against the commit. Both jobs
used their own temporary build directories and removed them after completion.
This was not a fresh user-managed machine, hosted CI, or a test of later
working-tree changes.

The test job covered 352 Rust tests, five real-data examples, all 16
selected-versus-clean affected tests, benchmarks and scripted evaluator
controls. The standard evaluator suite ran 35 tests with five optional skips;
a separate run with cached optional Python packages passed all 35. The
install job covered the 14 compressed-input resource cases, 4,132 projection
comparisons against PROJ, GEOS checks, 95 vector-format checks, spatial joins,
35 polygon interchange checks and 74 polygon-area checks. The independent H3
C comparison was not supplied. See [Linux verification](../ci.md) for the
job contents and assumptions.

This evidence predates the subsequent resource, notice and documentation
changes. It is not a release-candidate approval, a whole-job resource quota
verification, an independent rights clearance, or proof of correct behavior on
other platforms. The fresh Ubuntu installation evidence at `6018099` remains
limited to its tested revision. Rerun the required jobs and assess the
installation on the final immutable candidate.
