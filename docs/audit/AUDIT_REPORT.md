# Cairn production engineering audit

## Scope and baseline

The audit starts from `f3cbf646df4850de40fd30c6038a7839b501653c`. The worktree was clean. The Windows and Android distribution from the preceding work is the baseline binary. It uses network IDs 6, 7 and 8 and an exact 37 million CRN subsidy budget. Changes in this audit preserve the current consensus, network identities, address and wallet formats, existing data, and protocol framing.

The implementation and regression source is `7349c17e5ecb1c3aca6d861d748f9fd1daf535ce`, followed by the offline desktop display correction in `da706e3`. The final local package records the corresponding audit documentation revision. Nodes used in all measurements ran with disposable profiles. The test workstation and release scope are recorded in the linked reports.

| Phase | Scope and evidence |
| --- | --- |
| Discovery and baseline | Inspect source, client entry points, CI and Git history. Run peer uptime and five-node payment workloads using the sealed baseline binary. |
| Network remediation | Verify frame budgets, download deadlines, duplicate work and recovery from unavailable bodies. Record observations in `NETWORK_ANALYSIS.md`. |
| Node and client status | Expose synchronization evidence in the local and wallet status paths. Exercise unknown and disconnected cases and preserve wallet freshness semantics. |
| Android and desktop responsiveness | Trace background callbacks to visible updates. Preserve live controls across refresh and test view identity on the available targets. |
| Correctness and security | Review arithmetic, dependencies and production boundary behavior. Re-run baseline and regression suites on the changed source. |
| Distribution and repository | Check package inputs, privacy, branch ancestry, validated source, and candidate artifacts before any remote update. |

## Findings register

| ID | Finding | Evidence | Status |
| --- | --- | --- | --- |
| APP-01 | Routine Android status calls rebuilt the Network screen even when state was identical. Home also rebuilt on block or wallet updates. | `WalletActivity.requestStatus` previously reinstalled the header, controls, and navigation through `setContentView`. | The callbacks update existing views. Device frame timing remains open. |
| APP-02 | Offline Desktop details labeled a cached peer count as live. | The narrow offline Network fixture displayed a historical peer count under **Connected peers**. | The same fixture now labels the count as last-known. |
| NET-01 | A slow or unavailable block response could disconnect a responsive peer. | The previous 45-second per-object check terminated the session even when other bodies advanced the batch. | Body progress and transport liveness now have separate deadlines. |
| NET-02 | Four block requests per locator round and overlapping requests across peers limited efficiency. | Two equivalent sources sent 148,475 bytes for the 96-block fixture that one source served in 74,253 bytes. | Reservations are shared across live sessions. See the measured runs. |
| SYNC-01 | Node and wallet status previously exposed height without explaining synchronization state. | `Engine::status` and the TLS wallet `status` command. | Fields are additive. Desktop, Android and iOS source render the shared status. |
| RPC-01 | External history rows bypassed bounds applied to balances. | `Endpoint` returned unchecked amounts and Android parsed them on the UI thread. | The shared endpoint now bounds page size and signed grain values before rendering. |
| REPO-01 | Remote `main` is behind the current audit base. | Remote `HEAD` resolves to `main` at `884117c`. All eight other remote heads are ancestors of the current base. | Ancestry verified. GitHub activity and publication pending. |

## Evidence index

| Area | Code and validation |
| --- | --- |
| Discovery, synchronization, reorganization, and limits | `src/node.rs`, `src/store.rs`, `src/wire.rs`, `tests/system.rs`, `tools/test-peer-stability.ps1`, `tools/test-peer-churn.ps1`, `tools/measure-sync.ps1` |
| Consensus, signatures, issuance, fee rounding, and UTXOs | `src/consensus.rs`, `src/codec.rs`, `src/ledger.rs`, `src/fees.rs`, `tests/consensus.rs`, `tests/issuance.rs`, `tests/arithmetic.rs`, `tests/model.rs`, `tests/mempool_stress.rs` |
| Wallet backup and restore, concurrency, stale connection, pending funds | `src/wallet.rs`, `src/workspace.rs`, `src/rpc.rs`, `src/phone.rs`, `tests/wallet_workspace.rs`, `tests/wallet_events.rs`, `tests/wallet_responses.rs`, `tests/phone.rs` |
| Native clients and mining | `wallet-ui/desktop`, `wallet-ui/android`, `desktop`, `mobile/ios`, `mobile/rust`, `tools/test-gpu-worker.ps1` |
| Recovery, dependency and release integrity | `tools/test-disk-full-linux.sh`, `tools/inventory.ps1`, `tools/audit-android.ps1`, `tools/privacy.ps1`, `tools/package-linux.ps1`, `tools/package-wallet-ui.ps1`, `.github/workflows/ci.yml` |

- [Network diagnosis and protocol compatibility](NETWORK_ANALYSIS.md)
- [Performance measurements](PERFORMANCE_REPORT.md) and [application refresh](APPLICATION_PERFORMANCE_REPORT.md)
- [Arithmetic verification](ARITHMETIC_AUDIT_REPORT.md) and [confirmed defects](BUG_DISCOVERY_REPORT.md)
- [Test evidence](TEST_REPORT.md) and [security review](SECURITY_REPORT.md)
- [Code cleanup](CODE_CLEANUP_REPORT.md), [distribution](DISTRIBUTION_REPORT.md), and [repository reconciliation](REPOSITORY_REPORT.md)
