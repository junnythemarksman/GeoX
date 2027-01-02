# Synthetic trusted launcher prototype

On 2027-01-02, the opt-in `scripts/check_trusted_launcher.py` prototype
ran three synthetic cases on a prepared WSL2 host and an Ubuntu 24.04.5
Hyper-V guest. Each new systemd user service placed its client, observer
and workload under a shared 512 MiB memory and one-CPU bandwidth limit.
The workload had a separate 32 MiB limit. The external test manager,
systemd and report redirection were outside that limit.

On both machines, the positive case returned two zero exits. In the group
OOM case, both synthetic workload processes exited with SIGKILL, the local
workload `max`, `oom`, `oom_kill` and `oom_group_kill` counters increased,
and the parent had no local OOM event. The third case stopped its service
while the synthetic tasks were gated, before workload release. All three
service cgroups were removed. This cancellation case does not demonstrate
interruption during an active workload.

The prototype's SHA-256 for the guest run was
`fa308aaef6fece297832249c4e6a7d99c9875b1da7fe5a7baba1cbee9a60cc5a`.
The guest used the updated aggregate-probe helper
`ab5ecb2476d9275e667e564f58e963f647b5c7d591aec294459e96345885ed39` and
the bounded helper from `90bccf3`
`a6fb8e3197c908da21abcd67e858c3651c23e8a1494d175193be29e6dd1b115c`.
The guest result SHA-256 is
`acd861ef8c5d016ae44dfac3fcd2534815cd76109991106f77c94b0b29510acf`.
Private copies remain on both machines. These runs did not execute GeoX,
test a project volume, enforce disk limits or verify a release artifact.

An independently reviewed opt-in real-GeoX integration was developed
afterward. Its execution and resource claims require separate evidence.
The [test plan](../m4-trusted-launcher-test-plan.md) identifies the
remaining checks and the trusted infrastructure outside the cap.
