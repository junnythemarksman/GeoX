# M4 candidate verification: `f84f61b`

The candidate source revision was
`f84f61b10ad144ab68dc50e98259cea71f6de527`. This record reports tests of
that revision; adding this record does not change the tested revision or
constitute a release approval.

On 2027-01-02 both Linux CI jobs passed from a verified Git export of all
500 files and executable modes. The prepared host ran Ubuntu 24.04.5 on
WSL2 x86-64, Python 3.12.3, Rust 1.95.0, PyArrow 23.0.0 and verified DuckDB
2.0.1. The test job passed 365 Rust tests, 16 affected-test parity cases,
five open-data examples, 119 agent evaluation tests (six optional skips),
and the installer and launcher tests. The install job verified the installed
payload, documentation and skill, matching review and plan hashes, resource
boundaries, and the PROJ, GEOS, vector and polygon checks. The optional H3 C
comparison was not supplied. These were local jobs, not hosted CI or a new
stock installation. Build outputs were removed.

The prepared Ubuntu 24.04.5 Hyper-V guest installed that candidate offline
with GEOS and passed all 25 bounded execution cases. These included
concurrent jobs, full storage, group OOM, cancellation, worker and service
timeouts, blocked reporting and publication boundaries. Separate synthetic
checks observed aggregate CPU throttling and forced service termination.
The installed checksum manifest and all 22 runtime notice digests verified.
All job cgroups disappeared after their tests. The guest's prior crash
pattern was restored byte for byte and the temporary loop volume detached.
The guest retained its earlier user-namespace setting and was not a fresh
stock OS. The [previous detailed resource record](m4-resource-slice-7d3e2a6.md)
describes the test method and exclusions; initial dispatch, OS services,
caller destinations and backing-store overhead remain outside the limit.

Private evidence remains under `.geox-private/` and is not distributed. Its
fingerprints are:

| Evidence | SHA-256 |
| --- | --- |
| Full source archive | `797e2407876c1c24c2ee8e4f80ad897540231dadac0ca145242e55d837b3b471` |
| CI test log | `8807447d21254107dd2e3f1a7c4bc50a2c5c324cacd00be75c718ca32145ceef` |
| CI install log | `65c121a8ef8e0148a6713ee3aa621a9486a8c5ad3f4dadfdcbf0efe38212ae12` |
| Guest evidence archive | `c8da22735f0b2bcc9e21b53966e0b1313bbf290ff535cbfdaa03325ac10d0b58` |

These results do not clear the remaining naming and third-party binary
distribution questions or prove a restricted autonomous-agent workflow.
See the [rights review](../m4-rights-review.md) and
[agent evaluation](../m4-agent-evaluation.md).
