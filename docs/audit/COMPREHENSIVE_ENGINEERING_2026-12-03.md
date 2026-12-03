# December 3 engineering review

## Baseline and boundaries

The review started from clean `main` at `d6cd59b0d749e9405e4feac7293e79f613a45e4b`. The installed Windows shortcut was from the sync-status update. The project ships the Rust node and CLI, the native desktop and Android wallets, and the Swift iOS client. Older client trees remain separately configured for compatibility, with dedicated build paths.

Use disposable Regtest profiles and wallets. Keep genesis, addresses, wallet envelopes, wire formats, consensus and monetary policy intact. The preceding production audit provides historical evidence. Its results do not count as reruns for this revision.

| Review area | Implementation surfaces | Planned evidence |
|---|---|---|
| Consensus, issuance, arithmetic and payments | `codec`, `consensus`, `ledger`, `fees`, `wallet` | Vectors, issuance oracle, replay, transaction lifecycle and exact-grain assertions |
| Storage and concurrency | `store`, wallet indexes and intents, profile leases | Lock contention, recovery, reindex and concurrent suites. Disk-full and ThreadSanitizer depend on a suitable Linux target |
| Synchronization, discovery and backpressure | `node`, `wire`, `traffic`, `wallet_updates` | Six-node payments, steady peers, two-source sync, normal disconnect recovery, existing frame-bound checks |
| Wallet trust and API boundaries | `rpc`, `phone`, `phone_wallet`, `wallet_client`, Rust FFI | Local authentication, TLS identity and network validation, wallet lifecycle, delayed or conflicting operations |
| Clients and platform lifecycle | `wallet-ui`, `mobile`, `desktop`, `clients`, `desktop-shared` | Strict lint and client suites, release smoke tests, targeted process lifecycle checks |
| Dependencies and distribution | Lockfiles, Gradle graphs, build and CI scripts, package manifests | Advisory and license inventory, source privacy checks, reproducible artifact integrity checks and verified Git ancestry |

## Baseline observations

- The primary Windows desktop suite returned 27 passes, one failure and four default skips. The GPU supervisor test expected a disconnected worker and saw a timeout. The failure occurred while the core suite was building in parallel.
- The first runner invocation dropped the argument separator before Clippy's warning flags. Passing the argument list as an array corrected the invocation. The strict desktop and core Clippy checks then completed.
- `cargo-audit` was unavailable. The repository's OSV inventory command is the alternative for the locked dependency lists.

## Remediation and final verification

The source corrections are in `aaaec694259c6e10a8fd19ea9bf18eb2f9eca247`.

| ID | Severity | Finding and correction | Verification route |
|---|---|---|---|
| QA-01 | Medium | The GPU supervisor test expected a shell process to start and exit within two seconds under contention. The baseline observed a timeout. Move reply, timeout, disconnection and cancellation assertions to an in-process channel. Keep a subprocess test for actual pipe closure, using the production startup deadline. Production mining deadlines are unchanged. | `supervisor_handles_exit_timeout_and_stop` and `child_exit_closes_reply_pipe` |
| STORE-02 | Medium | The interrupted-deletion rollback path used a hard link on Android despite the wallet writer's Android-specific SELinux workaround. Share the existing target-specific no-overwrite publication operation. If publication fails, the staged encrypted wallet remains available for recovery. | `staged_recovery_preserves_both_files_on_conflict`, wallet lifecycle tests, Android native compilation |
| NET-03 | Low | Ordinary peer I/O failures could be logged as `wallet-operation-failed`, as observed during connection establishment in the baseline. Classify refusal, reset, timeout and closed connections without logging raw OS error details. Preserve stable protocol reason strings and use a peer-specific fallback. | `peer_failure_labels_distinguish_network_errors_and_hide_details` |
| CI-02 | Low | The Android job built the preview flavor without running its unit tests. Add the preview unit suite to the same strict job. | Local Gradle preview suite and hosted job when available |
| DOC-01 | Low | The README referred to an open-existing affordance and a desktop mining job size. Describe directory discovery and continuous mining. | Cross-check against the active client and wallet guide |

### Executed workloads

The baseline workload executable came from the prior delivered build. The host used Windows build 26200, PowerShell 7.6.9 and an Intel Core i5-8265U with eight logical CPUs. All network measurements used loopback. The audited changes preserve proof of work, subsidy, addresses and transaction encodings. Reported network latencies include polling and the effects of simultaneous host build activity.

| Workload | Command or entry point | Observed result |
|---|---|---|
| Payments and replay | `tools/demo.ps1 -Exe EXE -Nodes 6 -TransferRounds 16` | 16 transfers and 16 receiver history rows. Receiver spendable balance was 1,600,000,000 grains. Backup restoration and replay passed on every profile. Duration 52.47 s. Peak sampled aggregate working set 64.29 MiB. |
| Peer stability and restart | `tools/test-peer-stability.ps1 -Exe EXE -Seconds 180` | 160 samples over 180.17 s, all with both peers connected. The deliberate stop was observed and reconnection took 108 ms. Aggregate private bytes fell from 2,633,728 to 2,469,888, while handles moved from 228 to 229. |
| Genesis synchronization | `tools/measure-sync.ps1 -Exe EXE -Archive ARCHIVE -Sources 2` | Verified convergence on a 96-block archive in 6.21 s. Follower reported 72,056 received P2P bytes and a peak sampled working set of 8.41 MiB. |
| Rebuilt CLI payment and sync rerun | Same six-node and two-source commands | Repeated 16 payments, backup restoration, and replay with the same 16 CRN receiver balance. The payment demo took 83.88 s and peaked at 51.14 MiB sampled working set. The same 96-block sync fixture verified in 8.68 s and recorded 79,752 received bytes. |
| Network separation and file compatibility | `tools/verify-networks.ps1`, `tools/test-address-listener.ps1`, `tools/test-profile-migration.ps1 -SameDiskFormat` | Each chain mined, synced, replayed, and rejected cross-chain data in disposable loopback profiles. Wallet listener identity and port survived restart on all three. The prior-version five-block profile reopened and replayed, with the wallet address and 100 CRN spendable balance preserved. |
| Serial durable storage | `measure.exe NEW-DIRECTORY 1000` | Built, validated, and committed 1,000 Regtest blocks in 91.28 s. The 2,232,320-byte database reopened in 121.24 ms and retained the same integrity digest. |
| Larger durable storage | `measure.exe NEW-DIRECTORY 10000` | Committed 10,000 Regtest blocks in 902.26 s, or 11.08 blocks/s. The 26,742,784-byte database reopened in 119.22 ms and matched its pre-close digest. The test includes nonce search and durable writes. |
| Wallet query workload | `measure_wallet.exe NEW-DIRECTORY` | 100 alternating samples per API path over 64 outputs and a 50-row history page. The single wallet-view request measured 10.91 ms median and 13.57 ms p95. Separate balance, status and history calls measured 31.42 ms median and 35.07 ms p95. The single-request path predates this audit. The test checked the same spendable balance and tip in both paths. |
| Connection cleanup | `tools/test-peer-churn.ps1 -Exe EXE -Connections 500` | 500 completed loopback connections, zero connection timeouts, and 40 deliberately held connections. Over 18.69 s, sampled private memory stayed at 1,282,048 bytes and threads at five. Handles sampled at 105 and returned to 104. Tip, shutdown and replay checks passed. |
| Rebuilt CLI peer stability | `tools/test-peer-stability.ps1 -Exe EXE -Seconds 180` | All 153 samples over 180.46 s had both peers connected. Restart recovery took 152 ms. Private memory fell from 2,662,400 to 2,498,560 bytes and handles from 228 to 227. Logs distinguished `duplicate-peer` and `peer-reset` during setup or deliberate shutdown. |

Baseline nearest-rank median and p95 across the 16 transfers were 274.72/581.26 ms for relay polling and 2,252.79/4,984.47 ms for block convergence. The rebuilt CLI run occurred with additional compilers active. Differences between the runs do not isolate a causal performance effect of the source changes.

### Advisory and privacy checks

Locked OSV inventories found 98 Windows CLI, 97 Linux CLI, 241 Windows desktop, 112 ARM64 Android bridge and 96 ARM64 iOS bridge registry dependencies. Each had declared license metadata. All five lists returned one match for `curve25519-dalek` 4.1.3. The advisory describes the nightly AVX-512 backend at this version. The pinned builds use stable Rust, and the Linux package and nightly sanitizer launcher explicitly select the serial backend. [RustSec RUSTSEC-2026-0620](https://rustsec.org/advisories/RUSTSEC-2026-0620.html)

The Android Maven inventory resolved 177 dependency coordinates across 261 build, test and runtime scope occurrences. OSV returned zero matches for those coordinates.

A tracked-file scan reported zero matching wallet, node database, credential, or compiled package filenames. A separate tracked-content scan found no matching operator path, common hosted access-token, cloud key, or private-key markers. These are specific pattern checks.

### Client and package checks

| Suite | Command or evidence | Result |
|---|---|---|
| Primary desktop | `cargo clippy --release --locked --offline --manifest-path wallet-ui/desktop/Cargo.toml --all-targets -- -D warnings` and `cargo test --release --locked --offline --manifest-path wallet-ui/desktop/Cargo.toml` | Strict lint passed. The regular suite passed 29 tests. Running the ignored set with the rebuilt CLI also passed all four checks, including GPU/CPU agreement, rendering, and two real operator workflows on loopback. |
| GPU lifecycle repeats | Primary desktop test executable with filter `mining::gpu_worker::tests` and `--test-threads=2` | Twenty repetitions covered forty test executions with zero failures in 16.65 s. |
| Legacy desktop | Equivalent format, strict lint and release suite using `desktop/Cargo.toml` | Twenty-one regular and two separately invoked hardware and operator tests passed. |
| Compatibility workspace | Equivalent format, strict lint and release suite using `clients/desktop/Cargo.toml` | Three tests passed. They checked exact amounts and privacy, QR image reading, and compact and wide wallet rendering in both themes. |
| Native wallet bridge | Equivalent format, strict lint and release suite using `mobile/rust/Cargo.toml` | Strict lint and two tests passed. They checked handle lifetimes and network selection through the host-side adapter. |
| Android | `tools/build-android.ps1 -NativeOnly -Offline` and Gradle `testLiveDebugUnitTest testPreviewDebugUnitTest lintLiveRelease assembleLiveDebug assemblePreviewDebug bundleLiveRelease` | Both native ABIs built, and 14 unit tests passed in each app flavor. Strict lint passed. APK signature, 16 KiB alignment, ABI payload, bundle structure and privacy checks passed. The APK signer matches the last APK installed on the Samsung. |
| Retained Android application | Gradle 8.14.8 `:app:testDebugUnitTest :app:lintRelease :app:assembleDebug :app:assembleDebugAndroidTest :app:bundleRelease` | Five JVM tests passed. Lint, APK, AAB and instrumentation-package assembly passed. The JVM suites were rerun with `--rerun-tasks` on both Gradle projects. |
| Windows and Android distribution | `tools/check-wallet-release.ps1`, `tools/package-wallet-ui.ps1` and disposable desktop launch | Matching version metadata, desktop start and clean exit, and package privacy verified. The 742-file payload passed the privacy scanner. |
| Windows installation | Packaged `Install-Cairn.ps1 -InstallRoot DISPOSABLE -NoShortcut` | Both installed executables matched the package hashes. The installed CLI returned the expected Regtest genesis. |
| Packaged Windows GPU | `tools/test-gpu-worker.ps1 -WalletExe EXE` | NVIDIA MX110 and Intel UHD 620 both passed worker startup and the validation scan. Each processed 524,288 hashes, measured at 3,938 and 7,918 ms respectively, including the tool's worker overhead. |
| Linux reproducibility | `tools/package-linux.ps1` with the matching locked OSV inventory and the musl target | Two clean same-host CLI builds matched at SHA-256 `392c3faafe504dc5c8a263e72198e8f2e8eaefa41d7498851f236618afbb2340`. The package's static ELF and privacy scans passed. Archive SHA-256 is `9beba7dcb4d9ad6cc8b1d1275b10535395761624ea7edbe886e024dcde76e86c`. |
| Linux installation and storage fault | `tools/test-linux-vm.ps1 -TestDiskFull` with the exact verified archive, offline QEMU and Alpine Linux 6.18.60 | Unprivileged installation verified 300 payload hashes. The two-node payment demo restored its wallet, matched the 1 CRN balance and replayed both chains. An 8 MiB guest filesystem exhausted space, rejected backup and node initialization, preserved the original wallet and database checksums, and recovered after freeing space. Guest exit code zero. |
| iOS source | `tools/package-ios-source.ps1` from a tracked source snapshot | Forty-four files passed the privacy scan. The source archive SHA-256 is `37abb241ddaf90c3b277e6d8669b9a46d94fe3c1e3d0f21f8065dcec30281b92`. |

### Windows core test inventory

`cargo fmt --check`, `cargo clippy --release --locked --offline --all-targets -- -D warnings`, and `cargo test --release --locked --offline` completed. The baseline core suite passed 60 tests. The fixed source passed **62 tests**, with zero failures and zero skips.

| Suite | Passed | Evidence covered |
|---|---:|---|
| Library unit cases | 17 | Fee policy, issuance boundary, real profile lease release, staged recovery, peer diagnostics, peer registration, frame budgets, TLS identity, traffic counting |
| Arithmetic, consensus and issuance | 10 | Wide fee oracle, exact schedule and aggregate supply, canonical genesis and signatures, target and nonce bounds |
| Mempool and ledger model | 2 | Fill and evict at policy capacity. Compare each committed state with an independent outpoint model |
| Wallet endpoint and payments | 14 | Exact payment, TLS pin and network selection, reconnection, concurrent clients, history, fee ordering and replacement, storage failure |
| System | 8 | Six processes, discovery, crash recovery, independent replay, pruning, losing and winning branches, delayed delivery and temporary future timestamps |
| Wallet updates, replies and workspace | 11 | Pending and confirmed transitions, invalid balances, uncertain broadcast, prior encrypted wallets, directory discovery, deletion, backup and restoration |

`cargo run --release --locked --offline --example fuzz -- 60` completed a 60-second seeded run over **15,859,029 inputs** across blocks, transactions, wire payloads, endpoint parsers and connection codes, with no reported failure. That example's output explicitly marks stateful spending and framing outside its campaign. The focused integration suites exercise those boundaries separately.

The Windows-hosted core, Rust client and JVM suites passed **156 test executions**, excluding the 40 additional GPU regression repeats. Six hardware, render or local operator tests skipped by default all passed when invoked separately. The release includes `Test-inventory.txt` with the test names from the local Rust binaries and the JVM results and timings from Gradle.

### Platform boundaries

The host detected zero authorized physical Android devices and zero online emulators. Windows exercised the no-overwrite recovery behavior and built the Android backend. Phone installation, Android SELinux recovery on a device, and device UI profiling remain unverified. macOS and iOS execution require the corresponding hosted runners. The Linux ThreadSanitizer runner requires a GNU host and nightly standard-library build. The Windows host has no WSL installation, the isolated Linux guest uses musl, and the installed Rust toolchain is stable. This pass exercised concurrency through functional tests and recorded workloads.

Review coverage is finite. The workload used up to six full nodes and 500 connection lifecycles. Extended WAN conditions, larger live peer topologies, device rotation and power use, sanitizer execution, and branch-coverage measurement have no new evidence in this local run. The validated local package is for distribution through the existing project workflow. Public launch infrastructure and store publication were outside the run.
