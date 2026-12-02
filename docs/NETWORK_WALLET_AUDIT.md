# Cairn network stability and wallet refresh audit

## Verified findings

1. Crossed inbound and outbound handshakes left each side choosing its own first arrival. The other session failed the duplicate check, and removal was keyed only by the endpoint. With both peers configured to dial each other, the old binary logged duplicate and peer-closed exits at startup and around a controlled restart. Once established, both retained one peer in all 24 samples over 93.8 seconds. This isolates a duplicate-session failure mode and does not establish the cause of every live disconnection.
2. The old peer worker announced mempool transactions on its 3-second inventory cycle. A 5-node star could take two cycles to propagate a transfer between spokes. The six baseline all-peer relay samples ranged from 3,925 to 6,560 ms. The benchmark includes the time to poll all receiving nodes through the CLI.
3. Both applications waited for scheduled wallet refreshes after node processing. The desktop alternated node status and wallet snapshots at a 6-second task interval. Android probed about every 7 seconds and then requested a wallet view including history when that screen needed it. Desktop repeatedly calculated unchanged views. Android combined connectivity and wallet I/O in one worker and could redraw a page after an unchanged node response. These are observed scheduling paths. Their quoted intervals are configuration, rather than a measured GUI latency distribution.
4. The storage engine already keeps owner-indexed coins and paginated history. The combined wallet RPC holds the pool lock while reading the selected tip, coins, and optional history so the view remains coherent through mempool updates and block commits. This audit did not observe an unindexed chain rescan in the regular balance path. An unbounded scan, socket leak, or storage deadlock was not established. Reducing redundant queries reduces lock demand while preserving the coherent read.
5. A local wallet's connectivity badge represents the authenticated node API and can remain connected with zero P2P peers. During four read-only live samples the two Mainnet nodes each reported one peer and matching height. The sampled Regtest and Testnet nodes reported zero peers. Existing processes did not have the new exit diagnostics, so their earlier disconnect reasons could not be recovered.
6. The peer, administrative RPC, and phone listeners accept TCP connections from nonblocking listeners. Windows can carry that mode to the accepted socket. Cairn set read and write timeouts without explicitly setting blocking mode. The isolated reproduction measured an immediate `WouldBlock` on an idle accepted socket. With blocking restored, the same read timed out after 204 ms. This confirmed that workers could spin instead of sleeping. A nonblocking write can also fail early under backpressure. The probe did not associate a specific live disconnection with such a write. [Microsoft Winsock accept documentation](https://learn.microsoft.com/en-us/windows/win32/api/winsock2/nf-winsock2-accept)

## Remediation and architecture

- `src/node.rs` arbitrates duplicate sessions in one registry. Both endpoints prefer the direction selected by the existing process nonces. The first session is valid in either direction and a competing nonce cannot evict it. A superseded worker cannot erase the replacement on exit. Failed dials have bounded exponential backoff and jitter. Two dials can be scheduled per wave. Local message processing no longer consumes the subsequent idle interval.
- `src/wire.rs` explicitly sets blocking mode for worker sockets before configuring their existing read and write deadlines. A loopback regression verifies that idle reads actually wait.
- Recently admitted transaction IDs now get an early inventory announcement from a bounded 256-entry publication log. Announcements still obey the existing frame budget, and scheduled inventory remains available to catch up. Only the ordinary validated submission path produces new entries. Chain relay and validation rules remain as before.
- `src/wallet_updates.rs`, `src/rpc.rs`, `src/phone.rs`, and `src/wallet_client.rs` add a bounded authenticated revision wait. Selected blocks, accepted mempool changes and detected expiry publish revision changes. A process epoch forces reconciliation across restart. The wait itself does not hold chain or mempool locks. Two slow waits can hold permits, and each wait ends within four seconds. The revision carries no wallet identifier and is advisory. Balances, fees, maturity, confirmation and reservation amounts still come from the validated wallet view.
- `wallet-ui/desktop/src/main.rs` and `model.rs` use a separate bounded watcher worker. The wallet snapshot job remains serialized with ordinary wallet work. The watcher scopes results to the active generation, wallet, chain and node. It coalesces changes and continues independent status probes.
- `wallet-ui/android/src/main/java/org/cairn/wallet/WalletActivity.java` keeps the watcher on a separate executor and uses a versioned Rust session. A change reads a wallet snapshot without repeating the status probe. Android preserves the scheduled probe and legacy fallback, avoids redrawing Home for an unchanged status, and ignores stale results after wallet or node changes. Backgrounding stops new waits and closing disposes the observer.
- `tests/wallet_events.rs` verifies real authenticated RPC and balance reconciliation across pending, confirmed, duplicate submission, missed revisions and a node restart. The peer-registry test exercises replacement and stale-worker cleanup. `tools/test-peer-stability.ps1` measures healthy mutually configured peers and recovery after a controlled shutdown.
- `CAIRN_LOG_PEER_ERRORS=1` now emits opt-in JSON connection events, durations, and sanitized reasons. `CAIRN_LOG_TIMINGS=1` records admission, block processing, and wallet-view duration in microseconds. Neither records account addresses, transaction bodies, tokens, or credentials.

The changes add no dependencies, database formats, consensus rules, or P2P frames. Applications fall back on older nodes. Child process diagnostics are now structured JSON when enabled.

## Dependency check

The existing OSV inventory script checked 97 locked core Rust packages, 240 Windows desktop packages, and 111 Android ARM64 bridge packages. All three scans reported the same advisory for `curve25519-dalek` 4.1.3. The advisory applies to that version’s AVX-512 backend, which requires a nightly build on x86-64. These candidates were compiled with pinned stable Rust 1.100.0. The advisory remains in the inventory and is relevant to different build configurations. The audit did not treat a version match alone as proof that an affected backend was included. [RustSec RUSTSEC-2026-0620](https://rustsec.org/advisories/RUSTSEC-2026-0620.html)

## Reproduction

Windows 11 Home build 26200, Intel Core i5-8265U with 4 cores and 8 logical processors, and 20,372 MiB visible memory. The baseline executable was the installed directory-settings build. The baseline and candidate trials used the same PowerShell harnesses, a single host, loopback TCP and disposable Regtest profiles. PowerShell CLI process startup and scheduling are included in the relay samples. The machine also ran builds and the user's existing nodes during parts of the audit. These measurements are a controlled functional comparison with host-load variability.

```powershell
cargo test --locked --offline --release
cargo clippy --locked --offline --release --all-targets -- -D warnings
cargo test --locked --offline --release --manifest-path wallet-ui/desktop/Cargo.toml
cargo clippy --locked --offline --release --manifest-path wallet-ui/desktop/Cargo.toml --all-targets -- -D warnings
cargo build --locked --offline --release --manifest-path wallet-ui/desktop/Cargo.toml
./tools/demo.ps1 -Exe <binary> -Nodes 5 -TransferRounds 6
./tools/test-peer-stability.ps1 -Exe <binary> -Seconds 120
./tools/test-peer-stability.ps1 -Exe <binary> -PeerExe <baseline-binary> -Seconds 20
./tools/test-peer-churn.ps1 -Exe <binary> -Connections 350
$env:CAIRN_LOG_TIMINGS='1'
cargo test --locked --offline --release --test wallet_events -- --nocapture
```

The prior node's endurance run used 90 seconds. The script reports the actual sampled span. The Android build used the pinned NDK 30.0.16248370 for both ABIs and the repository's NativeOnly build, followed by `testLiveDebugUnitTest lintLiveRelease assembleLiveDebug assemblePreviewDebug bundleLiveRelease`. The prerequisite setup and executable names are in the repository build guides.

## Remaining coverage

- The latency sample measures authenticated notification receipt and retrieval of the corresponding wallet response. Desktop frame delivery, physical Android foreground and background behavior, and a distribution across device latencies remain unmeasured. The 500 ms objective remains open at the screen level.
- This is single-host Regtest evidence. WAN loss and jitter, hardware routers, long-running public network behavior, real Android pairing and repeated physical device resume were outside the test environment. The existing TLS fixture covers a delayed handshake over loopback. It does not simulate packet loss on the P2P network.
- The measurements include bounded churn and two-minute healthy-peer endurance. They do not establish absence of leaks over hours or at production load. Per-link byte utilization, queue traces, and independently isolated database I/O duration were not collected.
- Wallet snapshots still serialize coherent reads against the mempool and chain update lock. There is no migration to an incremental balance database and no promise of 500 ms while the node is saturated. Detecting idle mempool expiry still depends on node activity or the next watch request.
- The phone gateway continues to rotate certificate and enrollment tokens on process restart under the existing security design. A device paired to the previous gateway may need re-pairing. The desktop local RPC endpoint can reread its node descriptor instead.
- The benchmark and fault tests used disposable profiles. The production rollout is recorded below.

## Measured results

| Single-host Regtest measurement | Baseline | Final build |
| --- | ---: | ---: |
| Transfer reachability at all five nodes, median of six | 5,407.89 ms | 367.82 ms |
| Transfer reachability range | 3,925.04–6,560.32 ms | 218.95–413.64 ms |
| Block convergence, median of six | 4,912.12 ms | 2,201.34 ms |
| Six transfers, confirmations and CLI observations | 85.66 s | 18.97 s |
| Sampled peak combined working set of the five nodes | 47.00 MiB | 49.71 MiB |
| Combined database allocation at end of workload | 716,800 bytes | 716,800 bytes |
| Stabilized two-peer endurance duration | 93.80 s | 124.90 s |
| Missing-peer samples in that endurance window | 0 of 24 | 0 of 52 |
| Combined process CPU time between first and last samples | 60.39 s | 1.08 s |
| Single observed initial peer establishment | 4,090 ms | 137 ms |
| Single observed recovery after controlled restart | 965 ms | 1,542 ms |
| Private memory after 350 connections and idle | 1,241,088 bytes | 1,277,952 bytes |
| Open handles after churn and idle | 104 | 104 |
| Threads after churn and idle | 4 | 5 |

Both five-node runs replayed all profiles and independently checked the receiver’s 600,000,000 spendable grains after six transactions. Both churn runs opened 40 idle connections, then closed 350 short connections with zero client connect timeouts. Both retained the original chain tip, shut down cleanly, and passed replay. The runtime samples show a modest increase in memory footprint and a large reduction in CPU use for the idle peer pair. They are not a memory-leak proof.

The final authenticated local RPC sample measured **0.653 ms** from signed submission to revision receipt and **41.651 ms** more to retrieve the pending wallet view. Engine timing in that run recorded **0.294 ms** for admission and **0.173 ms** for the pending wallet calculation. The confirmed view after test mining reported the same amount and zero unconfirmed balance. Mining and reconciling took **213.66 ms** in that same run. These numbers come from one Regtest fixture and exclude GUI rendering.

The legacy and final binaries exchanged protocol messages and reconnected after a controlled restart, but had **5 missing-peer samples out of 18** over the 20.28-second mixed-version run. The legacy endpoint still chooses its first arrival in a crossed handshake. The two updated nodes had no missing-peer samples during the longer healthy run. Compatibility is verified for connecting and recovering, with continued instability possible when a mutually configured peer still runs the old binary.

## Test and build status

- Core release suite passed 40 tests, including the new duplicate-session cleanup, idle Winsock read, and authenticated balance-event cases. Existing tests exercised malformed frames, failed authentication, reorganization and corruption, transaction conflicts, fee ordering, delayed TLS pairing, and restart recovery.
- Strict core Clippy initially identified the placement of a test module ahead of another item. The module was moved to the end of the file, and formatting and strict all-target Clippy passed on the reordered source. The compiled benchmark used the same runtime code and the same socket options.
- Windows wallet release suite passed 25 default tests and the two separately invoked operator tests covering node launch, pairing, Regtest mining and shutdown. Strict desktop Clippy and release compilation passed. Two other auxiliary tests remain ignored. The collected Windows executable opened its main window and exited with code 0 using a disposable profile.
- Android passed 9 JVM tests, release lint, and both native ABI builds. The debug APK passed zip alignment and signature checks. The unsigned release bundle passed bundletool validation. Gradle reported its existing tooling deprecation and package symbol-stripping messages.
- Rust dependency inventory used OSV because `cargo audit` was unavailable locally. No dependency or lockfile was changed. Advisory counts and the build-specific assessment are above.

Evidence is in the Codex workspace under `wallet-network-audit`. Start with `baseline-demo.json`, `final-demo.json`, `baseline-stability.json`, `final-stability.json`, `final-mixed.json`, `baseline-churn.json`, `final-churn.json`, `winsock-idle.log`, and `final-wallet-event-latency.log`. Build and test logs use the `final-` prefix. `final-builds/SHA256SUMS` identifies the local candidate artifacts.

## Local rollout, 2026-11-30

The Windows wallet and node executable in `dist/Cairn-Wallet-0.8.8-Network-Audit` match the audited build. All five package checksums passed. The wallet opened and shut down cleanly with a disposable profile. The project-folder and Windows Start menu shortcuts resolve to the audited wallet.

Five running Windows nodes shut down gracefully and restarted with the audited executable. The rollout reused the existing databases, executable paths with firewall rules, and P2P, admin, and wallet listener ports. Authenticated status checks verified each profile's original chain tip on startup. Follow-up checks found each Mainnet node at height 6,819 with the same tip and one peer in all three samples. The two Testnet profiles were at heights 7,448 and 0. Regtest was at height 0. Those three profiles had zero peers in the sampled windows. No incompatible profile was found among the running nodes. Existing wallet files and backups were preserved.

The Android APK from the distribution directory was installed in place on the connected Samsung after matching the existing signing certificate. The on-device SHA-256 matched the audited APK. Android reported a successful launch and the wallet process remained active after startup. The install kept the existing app data. Device verification covered installation and launch. Wallet-event latency, a fresh pairing, and sustained Wi-Fi behavior were outside this device check. Restarted phone gateways require a fresh pairing QR for existing phone connections. The store bundle is unsigned. No iOS package was built or tested during this rollout.

Operational evidence is in the local `wallet-network-audit` workspace as `live-rollout-result.json`, `live-rollout-followup.json`, `live-wallet-shortcuts.json`, and `android-rollout/device-result.json`. Previous node executables and manifests were saved for rollback outside the distribution directory.
