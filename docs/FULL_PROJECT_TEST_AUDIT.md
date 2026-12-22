# Full-project validation audit

The initial checkout and GitHub main were at `6467593`. The active public release was v0.9.12 with ten assets. The validation changes are in [39ded3e](https://github.com/v0di/cairn-crn/commit/39ded3ebad3eb8ad56dae113a2c778bebaec968b). Hosted evidence starts with the [audit branch run](https://github.com/v0di/cairn-crn/actions/runs/50946176628). The changes to date concern tests, CI, and documentation. They leave the production Rust build and the published packages at the existing release.

## Findings and changes

1. **Retired peer-stability command.** The released executable rejects the pre-cutover gateway command used by `tools/test-peer-stability.ps1`. The replacement checks live authenticated connections, unique peer counts, the verified wallet balance, follower reconnection, exact convergence, graceful shutdown, and replay of both archives. The original historical test and records remain in Git. Its mixed-binary case applies to the retired interface. Current compatibility coverage remains in the address and transport suites.
2. **Checks missing from CI.** The Linux job now exercises archive recovery against read-only input and output paths, truncated files, symlinks, and a dedicated 8 MiB filesystem. The Windows job exercises the privacy fixtures. Linux also runs the endurance test for a 45-second observation target, increased to 120 seconds for scheduled and manual runs. The original core, desktop, Rust bridge, Android and iOS build steps remain in the workflow. The protocol now links to pruned recovery and distinguishes its retained-data checks from archival replay.
3. **Intermittent Windows test shutdown.** The initial v0.9.12 core baseline failed the final follower shutdown assertion in the five-node fixture. Two repeats of the unchanged network test executable passed. The earlier assertion concealed whether the stop request failed, the child exited unsuccessfully, or the deadline expired. The fixture now reports those separately and retains the original timeout and assertions. The initial failure's production cause remains unconfirmed.
4. **Mobile bridge filesystem behavior.** A restricted Windows invocation failed to create the test wallet. All five tests passed when the same compiled test binary was rerun with full permission to use the isolated test directory. The initial environment-sensitive result is retained. The test does not establish a product defect.
5. **Dependency maintenance.** OSV checked 471 unique locked Rust package versions on 2026-12-22 UTC. It returned three informational notices for packages in the Linux desktop AccessKit dependency graph through `zbus` 5.19.0. The standalone packages have no patched release under those names and have moved into `zbus` 6. The locked dependencies and accessibility support stay in use. [OSV batch API](https://google.github.io/osv.dev/post-v1-querybatch/) · [zvariant](https://rustsec.org/advisories/RUSTSEC-2026-0370.html) · [zbus_names](https://rustsec.org/advisories/RUSTSEC-2026-0371.html) · [zvariant_derive](https://rustsec.org/advisories/RUSTSEC-2026-0372.html)

## Commands and measurements

Local testing used Windows x64 build 26300, eight logical processors and Rust/Cargo 1.100.0. Wallet, node, application and installer fixtures were isolated. On the audit code revision the complete local core suite passed 72 tests, with the endurance fixture run separately, and strict Clippy exited successfully. All 43 tracked PowerShell scripts parsed. All five shell scripts parsed on rerun using Git Bash after the restricted Windows process could not start it. Test identifiers below link scenarios to commands and scope. Historical reports keep their original results and commands.

| Evidence | Command or procedure |
| --- | --- |
| Core | Set `RUST_TEST_THREADS=1`. Run `cargo test --release --locked --offline --all-targets --all-features` and `cargo clippy --release --locked --offline --all-targets --all-features -- -D warnings`. |
| Endurance | `cargo test --release --locked --test clients sustained_authenticated_sync_and_reconnect -- --exact --ignored --nocapture`. The fixture emits its summary as `CAIRN_ENDURANCE`. |
| Windows samples | `tools/repeat-network.ps1 -NetworkTest FIXTURE -Repeats 2 -Evidence NEW_FILE` for the baseline. `tools/repeat-network.ps1 -Scenario Endurance -NetworkTest CLIENT_FIXTURE -Repeats 1 -EnduranceSeconds 60 -Evidence NEW_FILE` for the new scenario. Sampling interval 200 ms. |
| Replay | `cargo build --release --locked --offline --example replay`, followed by `tools/measure-replay.ps1 -ReplayExecutable REPLAY_FIXTURE -NewDatabase NEW_DATABASE -Blocks 32`. |
| Release smoke | v0.9.12 packaged binaries through `tools/smoke-cli.ps1`, `tools/smoke-desktop.ps1`, `tools/test-windows-installer.ps1`, and a hash-matched `tools/test-windows-setup-update.ps1` run. Isolated Node and Miner windows opened and closed cleanly. |
| Bridge | `cargo test --release --locked --offline --manifest-path mobile/rust/Cargo.toml`. The rerun used the identical compiled binary and a fresh disposable profile with filesystem permission. |
| Privacy | `tools/test-privacy.ps1 -RunDirectory NEW_DIRECTORY`, `tools/privacy.ps1 -Path SOURCE_ZIP` for baseline and audit source, and scoped `git log -G` checks over 156 reachable commits covering source, tools, mobile clients and CI. |
| CI | See [.github/workflows/ci.yml](../.github/workflows/ci.yml) and the audit branch Actions run. The Linux runner passed its 45-second endurance fixture and unprivileged archive-recovery checks. Separate macOS, Android and iOS Simulator jobs passed. |

Both unchanged five-node retries passed in 69.075 s and 58.987 s. The seven-process family reached 534.52–535.16 MiB working set, 479.00–479.61 MiB private memory, 993–995 handles, and 95–101 threads. The initial endurance run observed 76 samples over 95.731 s, with relay times of 1,188 / 375 / 712 ms, wallet refreshes of 372 / 542 / 459 ms, and a planned restart taking 5.595 s.

The sampled endurance run observed 53 samples over 77.362 s. It measured relay times of 757 / 782 / 399 ms, wallet refreshes of 322 / 319 / 329 ms, a planned restart of 2.834 s, and independently replayed archive sizes of 147,456 and 163,840 bytes. One test process, containing two nodes, peaked at 269.80 MiB working set, 262.18 MiB private memory, 152 handles, and 17 threads. The two fixtures have different topologies and work. Their numbers describe their own workloads. These samples do not establish a production-network latency or long-duration memory bound.

An independent 32-block Regtest replay on the same Windows host produced a 278,528-byte archive. Setup mining and commits took 41.929 s, reopening took 1.455 s, and replay took 31.771 s. Block acceptance p50 was 820.230 ms and p95 was 1,687.689 ms. This is a single local workload with disposable data.

The longer, 120-second target ran the same client test executable as the final local core suite. It passed with 113 observations in 130.821 s, three relayed blocks, and a 1.671 s follower restart. Relay measurements were 568 / 752 / 602 ms and wallet refreshes were 331 / 300 / 306 ms. The sampled peak was 269.63 MiB working set, 261.93 MiB private memory, 153 handles, and 16 threads. These are loopback measurements with a deliberately small chain.

## Traceability and scope

| ID | Verification and boundary |
| --- | --- |
| C01 | `tests/conformance.rs`, `tests/address_connections.rs`, and `mainnet_and_testnet_serve_independent_genesis_over_loopback` check chain identities, network pinning, and independent genesis. |
| C02 | `tests/parsers.rs` and `tests/conformance.rs` check canonical round trips, invalid and truncated encodings, and bounds. |
| C03 | `tests/conformance.rs`, `tests/kem.rs`, `tests/release.rs`, and transaction authorization tests use published correctness vectors and independent body commitments with standard implementations. |
| C04 | ASERT, independent genesis, work arithmetic, target and time fixtures in `tests/conformance.rs` and `tests/chain.rs`. |
| C05 | Independent epoch budgets in conformance tests. Coinbase, maturity, fee, and change assertions in `tests/chain.rs` and `tests/network.rs`. |
| C06 | `shorter_chain_wins_by_work_and_reverses_outputs`, the network fork-and-recovery fixture, and independent archive replay. |
| C07 | Five-node transaction and duplicate spend cases plus the client payment and reorganization suites. Dedicated congested eviction soak is outside this coverage. |
| N01 | Address-only bootstrap and isolated peer transport tests. Loopback evidence. Cross-host IPv6 remains unverified in this audit. |
| N02 | `loopback_nodes_learn_each_other_before_the_seed_stops` and the five-node post-bootstrap relay assertions. |
| N03 | Scope and signed advertisement tests in `src/discovery.rs`, `src/service_discovery.rs` and `tests/network.rs`. LAN and private-overlay verification is limited to scope and route fixtures. |
| N04 | Bootstrap fixture checks one unique peer across two sessions. The endurance test checks both directions during reconnect and live WalletSync. The Node UI was smoke-tested. A live UI counter comparison remains open. |
| N05 | Five-node independent processes, pruned/archive fallback, block and transaction relay, interrupted recovery, and three-chain loopback tests. |
| N06 | Scripted valid fork, convergence, seed loss and restart. Controlled packet-loss and latency injection were outside the exercised environment. |
| N07 | Bounded parser, admission and signed service tests. Long-running transport saturation is outside the measured workload. |
| N08 | Authorized role tests in `tests/transport.rs`, `tests/address_connections.rs` and `tests/network.rs`, including rejection of wallet access by the wrong identity and template access by the wallet role. |
| N09 | Endurance fixture, existing in-flight discovery cancellation test, and repeated seven-process tests. One original Windows shutdown incident remains unconfirmed as to root cause. |
| N10 | `scoped_service_discovery_respects_chain_role_and_opt_out`, public Wallet two-source tests, and Miner failover fixtures. |
| S01 | `tests/chain.rs` replay and reopen cases, endurance archive comparison, and previous-profile readers in client tests. |
| S02 | `archive_recovers_only_committed_writes_after_process_exit` and follower interruption and replay. Specific power-loss device behavior remains out of scope. |
| S03 | Truncated archive and checkpoint tests in Rust, releasable CLI recovery smoke, and Linux capability-specific fault steps in the workflow. |
| S04 | `pruned_node_syncs_reopens_reorganizes_and_supports_archival_wallet_fallback`. Generalized reorgs beyond retained history remain bounded by configured storage and available sources. |
| S05 | Deterministic bridge close invalidation, concurrent profile/pin mutations, peer cancellation, and repeated process workloads. Separate sanitizer instrumentation remains unverified. |
| S06 | Occupied destinations, preserved originals, archive lock contention, and disposable removal. Linux link and read-only paths have separate hosted checks. |
| W01 | Rust wallet/bridge tests, backup and restoration, wrong password, and exact desktop Wallet startup fixture. Full device-by-device recreation is outside the local results. |
| W02 | Rebuilt node and post-reorg checkpoint regressions in `tests/clients.rs`. The trusted fallback fixture handles rebuilt identity replacement. |
| W03 | Public quorum, trusted single-source, pruning and source-preserving fallback across `tests/clients.rs` and `tests/network.rs`. |
| W04 | Independent pending and confirmed amounts, fees, change, reservations and conflict checks in `tests/clients.rs` and the five-node network fixture. Unsure-outcome UI and congestion measurements remain separate. |
| W05 | Desktop and bridge session invalidation, network-specific catalogs, and locked scan regressions. Dynamic physical-device privacy remains unverified. |
| W06 | Local desktop Wallet, Node and Miner smoke. Android and iOS are hosted build coverage, with Android JVM checks. Physical device, camera, accessibility and full visual sweeps remain open. |
| M01 | `miner_uses_the_provider_on_the_verified_tip_even_when_listed_second` and independent client discovery and failover. |
| M02 | CPU worker limits, cancellation, template validation, persisted headers, restart and reorg tests. No GPU backend is under test. |
| P01 | Windows five-node baseline reruns and new-workload resource sample. Exact timings and process scopes are recorded above. |
| P02 | Sustained two-node authenticated workload plus separate five-node mixed sync, transaction and reorg scenarios. Neither run is an internet-scale soak. |
| P03 | Recorded relay, wallet refresh and restart timings. Independent stage-by-stage profiling of a long live catch-up remains open. |
| P04 | Windows sampled peaks and orderly closure, peer backoff and bridge lifecycle tests. A long idle decay curve and physical-device resource tracing remain open. |
| Q01 | Formatting, locked Rust and desktop/bridge checks, strict lint, and OSV locked graph scan. No independent license recertification of unchanged dependencies or Android transitive advisory inventory was executed. |
| Q02 | Bounded deterministic parser inputs and embedded Rust transport and storage regressions. Dedicated coverage-guided campaigns and sanitized native builds remain separate. |
| Q03 | v0.9.12 Windows installer checks, exact updater fixtures, CLI replay, and hosted platform builds. This audit leaves the published release in place and does not re-sign packages. |
| Q04 | Six scanner fixtures, tracked ZIP scans and scoped history pattern checks. Pattern coverage is narrower than a manual search for all personal data. |
| Q05 | Hosted platform matrix, Linux storage and endurance checks, Windows privacy fixtures, and documented local commands. |

## Component review map

- Consensus and data integrity cover `ledger`, `pow`, `transaction`, `header_chain`, `chain_index`, `store`, network parameters and the canonical encoders. The protocol guides and fixtures supply the expected behavior.
- Node operation and networking cover `node`, `operator`, `node_cli`, profile persistence, transport, discovery, role catalogs, and traffic accounting.
- Wallet and Miner cover the standalone commands, shared clients, encrypted storage and checkpoint paths, payment review, template validation and provider selection.
- Client coverage spans the desktop binaries, the Android Java and native bridge, the Swift iOS client, fixtures and platform build manifests. The mobile C boundary uses owned ranges supplied by its native caller and checked lengths at the adapter. Null and oversized buffers, one-time free and close invalidation are exercised by the bridge tests.
- Distribution coverage spans the installer, updater, package metadata, checksums, privacy scanner, documented launch procedures and in-repository build workflows. Historical evidence and unsupported paths remain identifiable.
