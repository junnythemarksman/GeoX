# Local M4 review checks for 056e98c

On 2027-01-01, the following passed against the checked-out commit
`056e98c6c6c62d781529a624f9f3f011bc8c937c` on a prepared Ubuntu 24.04.5
x86-64 WSL2 host, kernel `6.18.58.1-microsoft-standard-WSL2`. This is a
local review revision, not an approved release candidate or a fresh guest.
The checkout had two unrelated untracked files; neither was included in the
commit or tests.

Both `scripts/ci-linux.sh test` and `scripts/ci-linux.sh install` passed with
Python 3.12.3, Rust 1.95.0 and verified DuckDB 2.0.1. The test job included
352 Rust tests, 16 affected-selector tests, all five open-data examples and
CSV oracles. It ran 32 evaluator tests with five optional-library skips; all
32 passed in a separate environment with those libraries installed. The
independent H3 C check in the open-data example runner was not supplied.

The install job exercised the release build, Parquet oracles, 14 resource
cases including the 64 MiB boundary, and PROJ/GEOS references. It reported
4,132 matching projection cases, 95 vector CLI checks, 35 polygon interchange
checks and 74 polygon area checks. These tests do not establish whole-job
resource quotas or support for a different OS/CPU.

Gitleaks 8.21.2 scanned 43 local commits through this revision and reported
no findings. This is a pattern scan of local refs, not proof of the absence
of secrets in unfetched refs, generated artifacts or other files.

The [owner-confirmed fresh Ubuntu guest result](../m4-clean-host.md#installation-reassessment)
is for an earlier revision. The [M4 readiness record](../m4-progress.md)
lists release and ownership decisions still open. Any later revision must
be reviewed for changes relative to this evidence.
