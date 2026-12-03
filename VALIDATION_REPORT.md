# Cairn validation

## December 3 engineering review

The [current engineering report](docs/audit/COMPREHENSIVE_ENGINEERING_2026-12-03.md) records the audited source, regression tests, workloads, artifact verification and outstanding platform checks for the wallet recovery and peer diagnostics fixes.

## Earlier production engineering audit

The [audit index](docs/audit/AUDIT_REPORT.md) links the current test evidence, peer and wallet measurements, arithmetic verification, and distribution status. The 37 million CRN reports below document the prior release and protocol baseline.

## Exact 37 million CRN candidate

The baseline was `936d09bc17b8e2bba59538acd9571066dd3aeedd`. The Desktop source was clean. The economic study was committed before editing consensus. The original tracked tree included 18 core source files, multiple native client trees, CI and release tooling, protocol and storage documents, and 126 historical evidence files. The impact review covered old amount constants and identity assumptions across those areas. [Study](docs/ISSUANCE_37M.md) · [Reset record](docs/NETWORK_RESET_37M.md) · [Findings](REVIEW.md)

Initial tests found a stale network allowlist in the nonce scanner. Mining on the replacement chains failed with `block-identity` even though genesis-only replay succeeded. The fix uses the same IDs as the network definitions, exercises all three genesis targets and confines the regression check for earlier IDs to the test. The previous desktop listener test failed to compile because it asserted against an undefined address. It now parses and checks the actual advertised socket.

Baseline Windows core results were 51 passing tests using `cargo test --release --locked --offline -- --test-threads=1`. The first baseline run could not overwrite its executable. Three temporary development processes using that exact build were shut down cleanly before retrying. The installed operator profiles and preceding release directories were preserved.

Linux lab validation used the static `x86_64-unknown-linux-musl` executable, Rust stable 1.100.0, the NDK Clang with musl headers, and an isolated QEMU Alpine guest. `tools/test-linux-vm.ps1 -Archive Cairn-37M-Linux-x64-Lab.tar.gz -TestDiskFull` verified all 301 payload hashes, installed the CLI as uid 65534, mined and relayed a 1 CRN transfer, restored its encrypted backup, and replayed both nodes. Its disk-full test rejected backup and database initialization while preserving both original hashes and passed recovery after space was freed. Guest exit was 0. The Linux lab archive SHA-256 is `8496b52457c32584c2cd5ca753c78d5c8b6c761a5ade8fad51ba79e8c5667507`.

The Linux executable was rebuilt on the same Windows host from a clean `git archive` of `7ac5cb23b045cf7131e486bf81804534c34a7063` with a separate Cargo target directory and the same pinned compiler, native toolchain and lockfile. Both executable hashes were `47cfffc42745ca384490b489aa1041ce71be2426dc4aa8e315e906bea5ddd034`. Separate-host, Windows and Android reproducibility were outside this comparison.

The 2026-12-02 OSV inventories for Windows, Linux, desktop, and both Android Rust targets flagged `RUSTSEC-2026-0620`, affecting the nightly AVX-512 path in `curve25519-dalek` 4.1.3. The advisory excludes 4.x builds using stable Rust. The nightly race runner requests the serial backend. The normal Linux release gate requires an advisory-free inventory. The lab archive preserves the finding and was verified separately. [RustSec advisory](https://rustsec.org/advisories/RUSTSEC-2026-0620.html)

Android used JDK 21, Gradle 9.9.2, SDK 37 and NDK r30. `testLiveDebugUnitTest` and `testPreviewDebugUnitTest` each passed 11 tests. Strict `lintLiveRelease`, `assembleLiveDebug`, `assemblePreviewDebug` and `bundleLiveRelease` passed in the serial rerun. An overlapping build initially locked a generated resource file. Releasing the duplicate build process cleared it. The exact signed debug APK and unsigned AAB passed ABI inventory, 16 KiB load and APK alignment, signature verification and Bundletool validation. The separate Maven audit resolved 177 distinct coordinates and found zero OSV matches.

The Samsung reconnected on Android API 35. Its regular wallet and preview app used signers different from the candidate. With the owner's express authorization, the regular wallet app and its app-private data were removed and the exact verified debug APK was installed fresh. Android reported successful cold starts at 2,624 and 1,621 ms, and the process remained alive five seconds after each launch. This physical test covered installation and startup. Wallet payment and connection contract checks used disposable profiles in the automated suites. The software emulator did not finish booting. Windows generated a privacy-checked iOS source archive of 44 files. Xcode, iOS simulator and physical-device checks require an Apple environment.

The Windows x64 host used an Intel Core i5-8265U with eight logical CPUs, 19.89 GiB visible RAM, Windows build 26200 and Rust 1.100.0. The exact release wallet opened a disposable profile and closed cleanly. Its polling-based startup observation was 548 ms. `tools/test-gpu-worker.ps1` verified the startup vector, maximum nonce, and strict-target scans covering 524,288 hashes per adapter on the GeForce MX110 and Intel UHD Graphics 620 over DX12. Whole-run times were 2,811 and 6,370 ms respectively. These times include initialization and do not measure sustained mining throughput.

`cargo fmt --check` passed for the core, active and compatibility desktop trees, and Rust mobile bridge. Strict Clippy passed for the core, active desktop, and bridge. `cargo run --release --locked --offline --example fuzz -- 30 var/issuance-37m-fuzz-funded` executed 1,134,680 mutations in 30 seconds, using a funded spend and framing fixtures. No panic or failed invariant was observed. The race runner rejected the Windows host as designed. The available Linux guest uses musl and lacked the glibc nightly ThreadSanitizer environment.

The independent `u128` oracle passed at every one of the 12,640,736 positive heights. A handwritten vector initially put the two-grain to one-grain transition one block early. The floor of the remaining budget before epoch 32 is 861,473 grains, giving an epoch budget of 430,737. Its first 60,737 blocks receive two grains, ending at height 11,900,737. Height 11,900,738 pays one grain. The fixture was corrected without changing the subsidy code.

`tools/test-37m-reset.ps1` used the previous 0.8.8 node and new Windows CLI. On all three chains the candidate rejected the previous database, wallet file, and archive, the replacement genesis replayed, and the previous binary could still verify its data. `tools/verify-networks.ps1` mined 50 CRN of immature rewards on each chain, verified the independently expected initial work, synced a separate follower, and replayed both nodes. The first mining CLI calls took 96 ms on Regtest, 98 ms on Testnet, and 110 ms on Mainnet. Follower sync took 1,268, 338, and 337 ms respectively. These are loopback startup samples. The Mainnet and Testnet target is 300 seconds over sustained mining. `tools/test-address-listener.ps1` verified endpoint identity and graceful restart across the three networks. [Raw candidate evidence](evidence/issuance-37m/)

`tools/demo.ps1 -Nodes 5 -TransferRounds 24` completed 24 signed Regtest transfers, confirmed 2,400,000,000 grains spendable on the restored receiver, and replayed all five nodes at height 28. The candidate ran for 129.61 seconds, with a 42.22 MiB sampled peak aggregate working set and 696,320 bytes of database growth. The baseline completed the same workload in 432.34 seconds, at 42.68 MiB sampled peak and the same database growth. Poll-observed candidate relay at p50/p95 was 756/3,108 ms and convergence was 2,382/3,741 ms. The baseline was 4,424/9,183 ms and 5,268/11,659 ms. Background build load varied between runs. These observations describe the workloads and cannot isolate the schedule's performance effect.

The exact packaged CLI showed both peers in all 105 samples taken over 120 seconds, then reconnected 108 ms after a deliberate restart. The baseline had both peers in all 34 samples. The packaged CLI churn test completed 1,500 connections after opening 40 initial stalled connections. Seven attempts hit the harness's one-second dial timeout under that load. It finished with two threads, about 1.13 MiB of private memory after idle, clean shutdown and independent replay. `tools/test-profile-migration.ps1 -SameDiskFormat` verified five canonical blocks, restored the original encrypted address and four history entries, and reconciled a 100 CRN spendable balance. The script now queries the current wallet endpoint instead of the retired invitation command. A checksum-verifying Windows installer smoke test used a disposable install root and no shortcut and checked the installed CLI identity.

The final `cargo test --release --locked --offline -- --test-threads=1` run passed 55 core tests, including the shorter higher-work partition, recovery and replay, wallet contention, timestamp and signature checks, and the independent full issuance oracle. The transport test initially retained hardcoded network 3 in its server greeting assertion. Both request and response expectations now follow Regtest's declared network ID, and the final test still verifies wrong-token and oversized-frame rejection. The active desktop passed 28 ordinary tests and both explicitly enabled operator integration tests. The compatibility suites passed 20 and 3 ordinary tests, and the older wallet listener integration test passed with its preferred port occupied. The packaged release's privacy scan checked 746 files and found no matching secret or user-path patterns.

The Windows and Android package manifest records `ceca9cea6941e12bea0336c4c1c939b8b63b4ef7`. Subsequent source changes cover validation harnesses, fixtures, and evidence. Production consensus and client code are identical. The source bundle includes the final validation changes. The complete package includes a Windows installer and portable binaries, a debug-signed APK, an unsigned Android App Bundle, the verified Linux lab archive, and iOS source. Run `Get-Content SHA256SUMS` for the package checksum inventory.

The supplemental `cargo run --release --locked --offline --example measure -- NEW_DIRECTORY 5000` workload measured 5,000 serial empty Regtest blocks on the Windows host. The pinned release benchmark completed block construction, PoW, validation and durable commits in 387.16 seconds, or 12.91 blocks per second. The database reached 13,373,440 bytes, compared with 955,124 encoded block bytes. Reopening took 131.74 ms and reproduced the same integrity digest and 5,000 UTXOs. The run overlapped other local checks. It does not measure Mainnet transaction throughput. [Storage benchmark record](evidence/issuance-37m/storage-benchmark.json)

## Wallet connection, network list, and transfer indicators

The Desktop source was based on `f8d26cb92aaf6d484ad5c121fe8b70520aaf53ac` with existing local changes. A pre-edit manifest captured 244 source and documentation files. The previous release baseline recorded 46 core and 28 desktop tests. The current test host reported Microsoft Windows 10.0.26200, x64, with eight logical processors. Rust is pinned to 1.100.0. Android uses JDK 21 and NDK r30.

### Implementation and coverage

| Area | Code and verification |
| --- | --- |
| Measurement boundary | `src/traffic.rs` counts successful TCP reads and writes. Tests match both directions against independently read loopback bytes, exercise short I/O across eight threads, check monotonic epochs and resets, and verify shared wallet-watch meters. |
| Trust and selection | `tests/phone.rs` exercises TLS identity rejection, delayed handshakes, network mismatch, QR preview, connection persistence, competing writers, and wallet-only payment. Counter tests check fresh rates after node switches and cover the external node's separation from administrative traffic. |
| Catalog and storage | Local nodes use the same stack icon under full and pruned storage policies. A workspace regression saves both and checks that listing them preserves their database bytes. It also checks that truncated metadata is rejected by the storage reader. |
| Desktop | `wallet-ui/desktop/src/node_view.rs` checks that a selected endpoint stays pinned outside the filters and other endpoints follow local profiles. The desktop operator tests cover creating, selecting and shutting down independent nodes. |
| Android | The network list shows wallet endpoints across networks. An inactive endpoint uses the last explicit test result for filtering. Existing status updates supply traffic samples. JVM tests exercise filter combinations and formatting. |
| Terminology | The previous CLI command `phone info` remains accepted. `wallet-endpoint info` describes the same operation. The connection QR format and TLS allowlist carry forward. |

### Baseline and observed workloads

The comparison used `tools/test-peer-stability.ps1 -Exe <build> -Seconds 120` with two mutually configured Regtest nodes. Both runs used disposable loopback profiles. The test sampled the two peers and deliberately restarted one. Both builds had both peers present in every sample during the steady-state window. The timings came from a Windows host running other build work, so the samples describe these specific runs.

| Measurement | Previous release | Metered node |
| --- | ---: | ---: |
| Steady-state duration | 120.26 s | 121.18 s |
| Samples missing a peer | 0 of 109 | 0 of 38 |
| First connection | 205 ms | 2,081 ms |
| Reconnection after restart | 109 ms | 2,391 ms |
| Combined private memory at final sample | 2,490,368 B | 2,469,888 B |
| Combined handles at final sample | 229 | 228 |
| Disk footprint | 147,458 B | 147,458 B |

A mixed-version run with the previous package and the current release node observed both peers in all 41 samples over 45.72 seconds. Initial connection took 173 ms and the deliberate restart recovered in 88 ms. Both nodes shut down cleanly. It used `tools/test-peer-stability.ps1 -Exe <current> -PeerExe <previous> -Seconds 45`.

Windows denied replacing a Cargo test binary held by three existing processes. The complete suite was moved to an isolated build output. The first Android compilation caught a duplicate Java local variable in the node list. The final source separates the card status from the connection summary status.

- `cargo test --release --locked --offline --no-fail-fast` passed 51 core tests in the isolated output. The system suite exercised six-process discovery, signed transfer propagation, bootstrap loss, abrupt restart, replay, and partition recovery. All 14 endpoint tests and eight wallet workspace tests passed. Core formatting and strict Clippy passed.
- `cargo test --release --locked --offline --manifest-path mobile/rust/Cargo.toml` passed both host bridge tests.
- `cargo test --release --locked --offline --manifest-path wallet-ui/desktop/Cargo.toml` passed 27 tests. The separate `operator::tests -- --ignored` pass ran both operator lifecycle cases against the release node. Desktop formatting and strict Clippy with `--all-targets --features visual-fixtures` passed. The optional Activity render benchmark and physical GPU comparison were outside the run.
- `gradlew.bat --offline --no-daemon --max-workers=2 assembleLiveDebug assemblePreviewDebug bundleLiveRelease testLiveDebugUnitTest lintLiveRelease` passed ten Android JVM tests, release lint, and package builds. Both ARM64 and x86-64 compiled. The APK passed signature, 16 KiB alignment, and payload checks. Bundletool validated the unsigned bundle.
- The seeded stateful/parser run with `fuzz.exe 15 NEW-DIRECTORY` processed 492,537 mutations in 15.0 seconds, including 98,663 connection codes. It completed without a crash. Decode of the dark Windows fixture QR with ZXing 3.5.3 matched the synthetic endpoint, network, and fingerprint.
- The desktop glyphs use the bundled [Phosphor Fill 2.1.2 mapping](https://raw.githubusercontent.com/phosphor-icons/web/v2.1.2/src/fill/style.css). The narrowed desktop fixture shows the transfer details in a centered dialog with the two header indicators still present.
- The first fixture exposed a vertical offset in the copy icon beside a single-line address. The final icon anchors to the first text line in its interaction slot. The first compile of that adjustment caught an unresolved position helper. The final code uses the existing position type. Recaptured light and dark fixtures show the icons beside the full address or wrapped fingerprint.
- The packaged Windows wallet opened and exited with a disposable profile and no node executable alongside it. `tools/test-address-listener.ps1` exercised the two CLI names and verified restart, port reuse, and certificate reuse on isolated Mainnet, Testnet, and Regtest. The package privacy scan reported zero findings. All 737 checksums matched at `dist/Cairn-Wallet-0.8.8-Network`.
- Physical Android and emulator runtime checks were unavailable. ADB showed zero authorized devices and four offline entries. The APK signer differed from the previous installation. The Windows host supplied no Xcode. Packet-loss injection, hard disk exhaustion, sanitizer and race-detector instrumentation, and prolonged device or WAN resource measurements remain unverified. Native thread and process stress tests ran as listed above.

Raw Windows test logs are named `cairn-traffic-core-clean-target.log`, `cairn-traffic-desktop-verified.log`, and `cairn-traffic-android-final.log` in the test workspace. The loopback measurements are in `cairn-traffic-peer-{before,after,mixed}.json`. The final Windows captures are in `cairn-traffic-screenshots`. Android package checks and three-network Windows smoke results are included in the candidate's `Validation` folder.


## Desktop external nodes and mobile connection QR

The starting revision was `f8d26cb` with the existing Desktop working tree edits. Verification used Windows x86-64, Rust 1.100.0, disposable local profiles and synthetic wallets. Android builds used JDK 21 and NDK 30. The shared wallet transport remains TLS 1.3 with Cairn ALPN. This change added no dependencies.

| Area | Implementation | Verification |
| --- | --- | --- |
| External wallet operations | `src/wallet_client.rs`, `src/phone.rs` | `tests/phone.rs` exercises an exact desktop payment with a separate wallet directory, a remote-only connection, and no local blockchain. It checks fees, history, operator isolation and reconnect. |
| QR decoding and trust | `src/phone.rs`, `src/phone_wallet.rs`, Android connection form and iOS sources | The QR parser checks encoding bounds and canonical representation. Integration tests check desktop, Android workspace and iOS single-wallet previews without connections or saved changes. TLS identity, wrong chain, delayed handshake and ALPN have dedicated tests. |
| Settings durability and compatibility | `src/wallet_client.rs` | Tests check competing writers, lock contention, malformed saved trust, restoration of a legacy external connection, and unchanged settings after failed verification. Removing an external entry leaves the remote node running. |
| Local and external UI | `wallet-ui/desktop/src/{main,model,routes,dialogs,operator,statement}.rs` and Android `Controls.java`, `WalletActivity.java`, `WalletPane.java` | Desktop UI testing exercises active external selection and the local profile workflows. Android scanner, payment and receive sources are verified with Gradle. Native camera and clipboard behavior need a device. |
| Consensus and node operation | Existing chain and P2P modules | This change preserves consensus, wallet encryption and database formats. The core suite includes chain replay, cumulative-work fork choice, independent ledger accounting and isolated multi-process tests. |

The initial core suite caught a late-start regression. The default profile reservation now supports detecting a CLI node that starts after the app, while the saved-node catalog hides the unused profile. The follow-up suite caught an unused reservation masking a legacy external connection and persisting in an external-only workspace. Initialization and external saves now keep the reservation only where appropriate. The initial desktop run also caught a rename fixture that used the pre-transition Testnet directory. It now creates its fixture under the active Testnet storage path and retains the rename and persistence assertions. The Android compiler caught invalid screen references introduced for the scanner. The final source uses the existing screen enum.

The two-node Regtest stability probe sampled both healthy peers 53 times over 120.19 seconds and found both present in all samples. Initial connection took 261 ms. Connection after a deliberate restart took 5,231 ms. The processes used 2.62 and 2.47 MB of private memory at the measured point. The session log records duplicate handling, shutdown and errors around the deliberate restart. This is a local smoke and recovery workload.

The initial seeded 15-second parser and stateful validation run processed 754,594 mutations, including 150,864 connection QR inputs. The final 15-second run with `fuzz.exe 15 NEW-DIRECTORY` processed 1,133,828 mutations without a crash, including 226,495 connection QR inputs. A repeat that reused an existing fixture directory stopped before the campaign, as intended.

Five Windows fixture screenshots covered Network, Connect by address, Phone connection with copy icons, the optional QR, and Receive. A host-side test decoded the actual dark-theme QR screenshot with ZXing 3.5.3 and compared all three fields with independent fixture values. This exercised the same QR decoder as Android without a camera.

- `cargo test --release --offline --locked --no-fail-fast` passed all 46 core tests, including all 14 wallet connection tests, seven workspace tests, and the six-process discovery and recovery case. Core formatting and `cargo clippy --offline --locked --all-targets -- -D warnings` passed.
- `cargo test --release --offline --locked --manifest-path wallet-ui/desktop/Cargo.toml` passed 26 tests. The separate `operator::tests -- --ignored` run passed both local operator cases against the release CLI. An earlier run caught a stale node selection that could open wallet setup for a missing node. The final code verifies the saved node before offering setup. Release desktop Clippy passed with `-D warnings`. Physical GPU comparison and the optional Activity render benchmark were outside this run.
- `cargo test --release --offline --locked --manifest-path mobile/rust/Cargo.toml` passed both host bridge tests. The Android build compiled ARM64 and x86-64. `gradlew.bat --offline --no-daemon --max-workers=2 assembleLiveDebug assemblePreviewDebug bundleLiveRelease testLiveDebugUnitTest lintLiveRelease` passed nine JVM tests, release lint, and packaging. The APK signature, Android native-library and container alignment, payload privacy scan, and bundletool validation passed.
- The Android APK uses a different signing certificate from the last verified installation. The phone's installation was preserved. Camera, clipboard, live Wi-Fi and cellular behavior were outside the device checks because ADB had no authorized device. Xcode compilation, WAN testing, and sanitizer runs remain unverified for this candidate.
- The exact Windows release wallet opened and exited cleanly with a disposable profile and no node executable beside it. `tools/test-address-listener.ps1` verified graceful stop, restart and reuse of the wallet port and certificate on isolated Mainnet, Testnet and Regtest profiles.
- `tools/package-wallet-ui.ps1` produced `dist/Cairn-Wallet-0.8.8-External`. Privacy inspection reported zero findings and all 737 file checksums matched after the Desktop copy. The package contains the matching node and wallet executables, the Android test APK, an unsigned Android bundle, locked dependency metadata, licences and validation records.

## Wallet 0.8.3 pending Activity and fee previews

The three older running node processes shut down through authenticated local commands. This included two Mainnet nodes and one Testnet node. The follow-up inspection found none still running.

Isolated Regtest exercised pending outgoing and incoming activity, pagination while the transfer remained in the mempool, and the transition to Confirmed. The paired workspace test also compared the preview with the exact reviewed fee, checked a maximum-send preview, and sent successfully using the same approval after refreshing the preview. The legacy recovery path is bounded to eight recent signed intents and verifies amounts against earlier transaction proofs. Incoming pending transfers require the selected node to report its mempool activity.

The run passed 34 core tests, 17 desktop tests, and 5 Android JVM tests. Core and desktop strict Clippy and Android release lint passed. Both Android native ABIs were built. The APK signer matches 0.8.2. The iOS 0.5.3 archive passed source and checksum checks. Mobile runtime and iOS compilation were outside this run.

The release includes the matching wallet and node executables. All 732 package checksums matched. The packaged Windows wallet opened and closed with a disposable profile, and the shortcut targets 0.8.3. The release came from the active working checkout, which already included the prior fee-market and wallet edits.

[Core tests](var/activity-fees-083/core-tests.log) · [Desktop tests](var/activity-fees-083/desktop-tests.log) · [Android checks](var/activity-fees-083/android-gradle-083.log) · [Delivery](var/activity-fees-083/release-delivery.json)


## Focused wallet states 0.8.1 and iOS 0.5.1

The Windows lock status and password entry use separate centered prompts over the rendered Cairn page. The wallet clears balances, transaction history, receive data, and in-progress payments before composing the backdrop. Desktop uses bounded, frame-local GL renderbuffers with no CPU readback in the production blur. The OpenGL calls are limited to backdrop.rs and restore the framebuffer bindings before the dialog is drawn. Android uses RenderEffect where available and a downsampled cleared view on older supported versions. iOS layers a centered SwiftUI prompt over its blurred view. Public navigation remains available when the prompt is dismissed.

The Windows fixture captured both prompts at 480 × 720 and 1160 × 810 in light and dark. The modal-center check measured at most half a pixel of vertical offset across the final captures. Hover changes fill for primary and secondary buttons, including on dark surfaces and the header controls. The preview-only pointer fixture uses the same egui pointer handling as the live app. [Center measurements](var/focus-dialogs/modal-centering-final.json) · [Hover pixel check](var/focus-dialogs/hover-screenshot-final.json)

- Desktop passed 15 release tests, including the regression that inspects the actual cleared backdrop and the hover check for both button styles in both themes. Strict Clippy passed. Commands used locked offline dependencies and the visual-fixtures feature for tests. [Tests](var/focus-dialogs/desktop-tests.log) · [Lint](var/focus-dialogs/desktop-final-clippy.log)
- Android compiled the live and preview packages, passed five JVM cases and strict release lint, and verified the APK signature, native library alignment, and unsigned bundle format. The APK uses the previous development signer. [Gradle](var/focus-dialogs/android-gradle-081.log) · [Package checks](var/focus-dialogs/android-artifacts-081.json) · [Signer](var/focus-dialogs/android-upgrade.json)
- iOS metadata and the source archive checksum passed. The Windows environment has no Xcode and ADB detected zero authorized phones. Android runtime and iOS compilation and runtime remain open. [iOS packaging](var/focus-dialogs/ios-source-package.json) · [ADB check](var/focus-dialogs/android-device.json)
The 30-test core regression also passed. The source revision is ddd1de12f33757161dc927835a87e14d6c796896. Wallet package verification checked all 733 manifest entries. The packaged Windows application opened and closed normally with a disposable profile. The Desktop shortcut targets the verified executable. [Core tests](var/focus-dialogs/core-tests.log) · [Package manifest](dist/Cairn-Wallet-0.8.1/SHA256SUMS) · [Windows launch and shortcut](var/focus-dialogs/release-delivery.json)

The hover fixture is available with the usual desktop fixture command. For the Send button comparison, pass overview light 1160 810 OUTPUT.png 1 970 211 after --fixture. Omit the two coordinates for the idle capture.



## Banking wallet 0.8.0 and iOS 0.5.0

The redesign started at 90cc2691c32eed22799629c424767d2b74106efc. The installed Windows shortcut pointed to version 0.7.4, and the previous Android test APK was version 0.7.8. The active clients are wallet-ui/desktop, wallet-ui/android, and mobile/ios. The source revision tested and packaged is f2aa8776fb44965170571ea67f62752097311000. This work retains the wallet envelope, desktop workspace, node protocol, and consensus.

### Commands and results

The host used Windows x64, Rust 1.100.0 with the GNU target, Android SDK 37, and Android Build Tools 36.0.0. Tests used loopback nodes, temporary profiles, and synthetic wallet data.

| Area | Observed result | Evidence |
| --- | --- | --- |
| Rust consensus, storage, network, and wallet | 30 tests passed. The suite exercised fork selection by cumulative work, pruning, corruption handling, the six-process network, signed payments, TLS identity and invitation checks, and encrypted snapshot recovery. Core formatting and strict Clippy passed. | [Core tests](var/redesign/core-tests.log) · [Core lint](var/redesign/core-clippy.log) |
| Untrusted-input regression | The seeded mutation campaign ran for 30 seconds. It processed 1,595,063 block, 1,597,001 invitation, 1,594,683 transaction, and 1,592,927 wire inputs. The campaign excluded stateful spend and framing sequences. | [Mutation log](var/redesign/core-fuzz.log) |
| Windows wallet and mining | 13 tests passed, including the two loopback operator tests. Coverage includes reopening a previously created encrypted wallet, stale-state handling, auto-lock, the empty Overview, node profile independence, pairing, CPU mining and stopping, GPU nonce parity, and worker timeout and shutdown. Windows formatting and strict Clippy passed. | [Desktop tests](var/redesign/desktop-final-tests.log) · [Desktop lint](var/redesign/desktop-final-clippy.log) |
| Windows visual check | Captured 24 synthetic native-renderer screens from 480 to 1440 physical pixels. The set includes both themes, the Overview at 100%, 125%, 150%, and 200% application zoom, and compact Review, Unlock, Network, Receive, and Mining. Manual inspection covered representative narrow and wide screens. Both rendered receiving codes decoded to the fixture address, checked with an independently computed checksum. | [Screenshot inventory](var/redesign/layout-evidence.json) · [QR decoding](var/redesign/receiving-qr-test.log) |
| Rust mobile bridge | 2 host tests passed. | [Bridge tests](var/redesign/mobile-bridge-tests.log) |
| Android build and checks | Live and preview debug variants built. Five JVM tests passed, and strict release lint completed. The APK signature, previous signer compatibility, Android identity, 16 KiB alignment, and AAB format checks passed for arm64 and x86-64. | [Gradle](var/redesign/android-gradle-080.log) · [Package checks](var/redesign/android-artifacts-080.json) · [Identity](var/redesign/android-upgrade-compatibility.json) |
| iOS source | Version and build metadata, property-list parsing, and bundled Phosphor file checks passed. The 41-file source archive includes the Swift source and assets, and its SHA-256 checks against the archive manifest. | [iOS packaging](var/redesign/ios-source-package.json) · [Metadata](var/redesign/release-metadata.json) |

Commands ran from the repository root with the pinned local build environments. The desktop live tests set CAIRN_TEST_BIN to the verified compatible node binary in the 0.7.4 wallet package.

~~~powershell
cargo fmt --all -- --check
cargo test --release --locked --offline -j 2
cargo clippy --release --locked --offline -j 2 --all-targets -- -D warnings
cargo run --release --locked --offline --example fuzz -- 30
cargo test --manifest-path mobile/rust/Cargo.toml --release --locked --offline -j 2
cargo fmt --manifest-path wallet-ui/desktop/Cargo.toml --check
cargo clippy --manifest-path wallet-ui/desktop/Cargo.toml --release --locked --offline -j 2 --all-targets --features visual-fixtures -- -D warnings
cargo test --manifest-path wallet-ui/desktop/Cargo.toml --release --locked --offline -j 2 --features visual-fixtures -- --include-ignored --test-threads=1
cargo build --manifest-path wallet-ui/desktop/Cargo.toml --release --locked --offline -j 2
cargo rustc --manifest-path wallet-ui/desktop/Cargo.toml --release --locked --offline -j 2 --features visual-fixtures -- -C codegen-units=8
./wallet-ui/android/gradlew.bat -p wallet-ui/android --offline --no-daemon --max-workers=1 assembleLiveDebug assemblePreviewDebug testLiveDebugUnitTest lintLiveRelease bundleLiveRelease
./tools/check-wallet-release.ps1
./tools/package-ios-source.ps1
~~~

### Findings corrected during the redesign

- First-launch Overview now offers a route to Wallets. The regression test verifies the neutral no-wallet state and the Wallets entry point.
- Android confirmations update their existing overlay. The Activity view's scroll offset survives transaction detail navigation. Background refresh also preserves the current position on the primary screens.
- The compact Windows account area now keeps the selected wallet name visible. Network uses one connection panel and the header aligns to the content grid. Payment and activity figures use aligned numeric columns.
- The first compile identified a mismatched desktop layout callback return value and Android section heading arguments. Both were corrected. The first QR verification expectation used the previous Testnet prefix; the corrected oracle computes the address for the current chain independently.

### Platform limits

The Android SDK reported that its emulator hypervisor driver was unavailable. A disposable x86-64 emulator using software mode failed to become ready, and ADB found zero authorized physical devices. Android camera, pairing, touch layout, keyboard inset, larger text, rotation, and runtime behavior still need device execution. This host lacks Xcode and an Apple SDK. The iOS executable, SwiftUI rendering, iOS signing, and installation remain unverified. Windows zoom evidence comes from the application fixture. Native OS scaling, screen-reader interaction, and a full manual keyboard traversal were outside the observed results.
### Delivery

The Windows and Android package passed the privacy scan and all 733 entries in SHA256SUMS. The packaged Windows wallet created a window with an isolated profile and shut down cleanly. The Open Cairn Wallet shortcut points to that executable. Its SHA-256 is 9cf53a934dd7457a8ad9422f87a58f96c67d30315a2f84e48afd98d68f565b89. The Android test APK hash is 25bbcc64e44c3f74c875feb510cfb17e934bc7a6e9750221a2c04ea1e3cbfa60, and the unsigned AAB hash is aefb436f57c488e39870dd744ab16b7c2814a03f98fc9554995672ce503404d5. The iOS source ZIP hash is 3292a25cf5fbc465f70af2d8a1b43c75e7bec952a76138d99655f8c7c12ec227. [Wallet manifest](dist/Cairn-Wallet-0.8.0/SHA256SUMS) · [Wallet delivery](var/redesign/release-delivery.json) · [iOS source checksum](dist/Cairn-iOS-0.5.0-source.zip.sha256)

On the same Windows host, two fresh processes with empty disposable profiles created their first windows in 1729 and 114 ms. Working sets after six seconds were 108 and 105.9 MiB. Both closed normally. These samples cover startup and idle only. [Startup measurements](var/redesign/desktop-local-startup.json)

The source commit was pushed and its tip read back on the existing private wallet-interface-0.6.0 branch. [Push verification](var/redesign/source-push.json)


## Blue wallet interface 0.3.9

- Windows release tests passed at seven viewport widths between 340 and 1710 pixels. All 18 default desktop tests and both separately run hardware GPU and local phone-pairing tests passed. Strict desktop Clippy passed after removing an unused theme field. [Windows layout](evidence/wallet-039-desktop-layout.json)
- The launcher raster shows the same baseline at row 676 in all nine sampled columns of the 1024-by-1024 mark. The source uses one horizontal segment and an inset trail. [Logo measurement](evidence/wallet-039-logo-alignment.json)
- Android compilation passed for ARM64 and x86-64, including 4 JVM tests and strict release lint. APK signature, 16 KiB alignment and bundle validation passed. The APK uses the same development signing identity as the previous version. [Android release verification](evidence/wallet-039-android-artifacts.json)
- The iOS source archive includes the new SwiftUI layout, lock animation, artwork, pinned Rust dependencies, and Xcode project. The local source privacy scan found zero matches in 37 files. Two copies built from separate staging directories matched byte for byte. The hosted iOS workflow did not yield a compiled iOS build. [iOS source archive verification](evidence/wallet-039-ios-source.json) [Archive reproduction](evidence/wallet-039-ios-repeat.json)

## Wallet interface and mountain brand 0.3.8

- Windows GNU x86-64, Rust 1.100.0. Cargo test with locked offline dependencies, release profile, and the x86_64-pc-windows-gnu target passed 15 tests. Cargo clippy with the same target, locked offline dependencies, all targets, and warnings as errors passed. Coverage includes the mobile session on restart, wrong-password rejection, locked wallet commands, restoring pairing and backup, signed transfer, six-process discovery, fork recovery, and pruning/corruption.
- Android built both ARM64 and x86-64 native libraries, built the signed development APK and unsigned store bundle, passed all four JVM tests, and returned zero release lint issues. Bundletool and 16 KiB alignment validation passed, and the development APK signer matches the prior APK. The Samsung was upgraded in place from 0.3.7 build 12 to 0.3.8 build 13. The signed instrumentation fixture passed creation, encrypted backup, lock, wrong-password rejection, unlock and restoration in 1.382 seconds. The visible Android header and all five navigation tabs fit their display bounds with no overlap on the Samsung at 1080 by 2400. [JVM and lint](evidence/wallet-038-android-jvm.json) [Artifacts](evidence/wallet-038-android-artifacts.json) [Upgrade](evidence/wallet-038-android-install.json) [Device test](evidence/wallet-038-device.json) [Phone layout](evidence/wallet-038-phone-layout.json)
- Nine logo assets regenerated with matching SHA-256 digests. Two iOS source archives built in separate directories matched byte for byte. Package privacy scans found zero matches in 37 files. The iOS app requires Xcode compilation to check Apple SDK integration and rendering. The hosted iOS job did not start a macOS runner. [Reproduction](evidence/wallet-038-brand-reproduction.json) [iOS source artifact](evidence/wallet-038-ios-source.json) [Hosted job](evidence/wallet-038-ci-macos.json)

## Coordinated wallet release 0.3.7

- `tools/check-wallet-release.ps1` accepted version 0.3.7 and build 12 on Android and iOS. A deliberately mismatched build number in an isolated source copy was rejected. [Version check](evidence/wallet-037-release-metadata.json)
- Android ARM64 and x86-64 builds, four JVM tests, strict release lint, the APK signature and 16 KiB checks, and Bundletool validation passed. The Samsung reported 0.3.7 build 12 after the in-place update from 0.3.6. The signed instrumentation APK passed isolated creation, encrypted backup and recovery in 1.263 seconds. [Artifacts](evidence/wallet-android-artifacts.json) [Upgrade](evidence/wallet-037-android-install.json) [Device run](evidence/wallet-037-device.json)
- All 15 Windows core cases and the Rust phone bridge's host test passed. Strict Clippy passed for both crates.
- The live TLS wallet regression passed with 134 Regtest rewards. A split-payment case reports the single-payment cap. A true shortfall reports available funds and neither result supplies an approval token.
- The combined local export verified 1,317 files and included the current Windows wallet, Android APK and unsigned bundle, checksummed iOS source archive, and Windows and Linux CLI packages. [Export evidence](evidence/wallet-037-export.json)
- The iOS source ZIP contains the Swift app, Rust sources and pinned locks. The package privacy check found zero matches in 35 files. Checked the archived Swift view, shared phone wallet, Xcode project and release metadata against the current files. [Archive evidence](evidence/wallet-037-ios-source.json)
- GitHub blocked all hosted jobs before allocating runners. The Android and iOS job annotations cite account payments or the spending limit. No Xcode or Swift toolchain was available on the Windows host. The iOS simulator build and device signing need an Apple build environment. [Hosted run](https://github.com/v0di/cairn-crn/actions/runs/44971524265)

## Desktop wallet and fragmented balances

- The Windows desktop release suite passed 17 regular tests. The redesigned Activity cards and inline split-payment guidance rendered at 340 and 1,180 logical pixels. Hidden mode masked the amount in the guidance. The suite exercised every desktop tab at four widths.
- The separate Windows GPU parity test and the live-node desktop pairing and CPU mining test passed. Desktop formatting and strict Clippy passed.
- The Windows core suite passed all 15 tests with strict Clippy. A loopback Regtest fixture mined 134 rewards. It verified the separate funding errors, the precise maximum when the wallet exceeds 128 usable outputs, and a successful unsigned payment using an output beyond the first page after local reservations. The first sandboxed run blocked local sockets. Tests were rerun with loopback access.
- The Windows release executable started with isolated application data. The dashboard was inspected in a real window in both themes. The package privacy scan found zero matches and the Desktop export verified all 729 payload checksums. The package pairs the updated wallet with the previously verified compatible node executable. [Startup](evidence/finance-desktop-process.json) [Package](evidence/finance-desktop-package.json) [Export](evidence/finance-desktop-export.json)

## M39 project verification and app improvements

The Windows measurements used an Intel Core i5-8265U with 4 cores, 8 threads and 19.9 GiB RAM, Windows x64 build 26200, and Rust 1.100.0 GNU. The node tests used local profiles and synthetic wallets. Other package builds shared this host.

| Check | Observed result |
| --- | --- |
| `cargo test --release --locked --offline -- --test-threads=1` | All 14 core cases passed. This includes canonical consensus vectors, monetary conservation with an independent model, invalid signatures and double spends, duplicate and pruned block-body verification, corruption and format safeguards, six-process discovery and recovery, a shorter chain winning by cumulative work, and authenticated TLS pairing and encrypted restore. |
| Core formatting and `cargo clippy --release --locked --offline --all-targets -- -D warnings` | Passed on Windows. |
| `cargo test --release --locked --offline --test system -- --test-threads=1` with `CAIRN_TEST_BIN` pointing at the clean build | All five Windows system cases passed against that exact executable. [Binary digest and test count](evidence/m39-packaged-system.json) |
| `cargo test --manifest-path desktop/Cargo.toml --release --locked --offline -- --test-threads=1` | 16 regular Windows desktop tests passed. They cover compact layout, password remasking, wallet selection, encrypted recovery, privacy, fixed GPU buffer layout, and shader validation. The two hardware and live-node tests passed in their separate runs below. [Test log excerpt](evidence/m39-results.log) |
| `gpu_matches_cpu_across_networks_and_nonce_boundaries -- --ignored --nocapture` | NVIDIA GeForce MX110 returned the same result as the CPU for the tested genesis, short ranges and nonce boundaries. For 524,288 hashes, the CPU took 464.118 ms (1.13 MH/s) and GPU took 286.783 ms (1.83 MH/s) on this host. The timings cover the test's scan and readback loop with both devices already initialized. [Hardware result](evidence/m39-gpu.json) |
| `desktop_launch_enables_pairing_even_when_the_preferred_port_is_busy -- --ignored` | Paired over TLS on an available port, verified that the phone token cannot shut down the node, and mined two valid Regtest blocks through the desktop CPU worker. [Test log excerpt](evidence/m39-results.log) |
| Isolated Regtest, Testnet and Mainnet mining and replay | Each accepted its own height-one block with 50 CRN subsidy, rejected the cross-network input in the test and replayed from its configured genesis. [Network evidence](evidence/m39-network-boundaries.json) |
| `tools/demo.ps1` with five nodes and 12 transfer rounds | 282.78 seconds for the workload. All 12 transfers arrived and confirmed, the restored wallet had 12 CRN, and all five profiles replayed. Median observed relay and tip-convergence times were 7.36 s and 8.01 s, including RPC polling and competing builds. Peak sampled aggregate working set was 40.73 MiB. Aggregate private memory was 7.83–8.32 MiB across the sampled rounds and aggregate database growth was 680 KiB. These are short-run memory observations. [Samples](evidence/m39-network-load.json) |
| `tools/test-peer-churn.ps1 -Exe target/release/cairn-rust.exe -Connections 1500` | With 40 idle sockets and 1,500 subsequent connect/disconnect cycles, authenticated status stayed available, the tip stayed unchanged, and orderly shutdown and replay passed. Private memory stayed within a 32 KiB sampling range, reaching 1,241,088 bytes after the idle window. Total elapsed time was 57.42 seconds. [Churn samples](evidence/m39-peer-churn.json) |
| `cargo run --release --locked --offline --example fuzz -- 60 NEW-PROFILE` | 788,813 seeded block, transaction, wire and invitation cases in 60.066 seconds. The stateful spend and framing assertions passed without a crash. [Mutation counters](evidence/m39-fuzz.json) |
| `cargo run --release --locked --offline --example measure -- NEW-PROFILE 5000` | 5,000 serial empty Regtest blocks in 504.02 seconds, or 9.92 blocks/s. This includes work generation, consensus validation and durable database commits. The 8.50 MiB database reopened in 400.61 ms with the expected state digest. [Storage benchmark](evidence/m39-core-measure.json) |
| `cargo run --release --locked --offline --example measure_wallet -- NEW-PROFILE` | For 64 coins and 50 history entries, 100 runs per mode gave a single-request median of 33.59 ms and p95 of 162.44 ms. The three-request path measured 104.20 ms median and 425.44 ms p95. [Wallet benchmark](evidence/m39-wallet-measure.json) |
| Android native builds and verification | ARM64 and x86-64 build, four JVM cases, strict release lint, debug APK and instrumentation APK builds, unsigned AAB, signature and 16 KiB alignment, and Bundletool verification passed. The final 0.3.6 APK certificate matches the prior 0.3.5 development installer. The initial 0.3.6 packages and the final packages used different source revisions and produced different hashes. [Checksums and verification](evidence/m39-android-artifacts.json) |
| Android unsigned bundle comparison | Rerunning all 50 Gradle bundle tasks with the same staged Rust libraries produced the identical unsigned AAB. This comparison covers the Gradle stage on this host. [Clean Gradle comparison](evidence/m39-android-reproducibility.json) |
| Android physical upgrade | The connected Samsung SM-A057M reported 0.3.6 (version code 11) after the in-place update from 0.3.5 (version code 10). [Device package evidence](evidence/m39-android-install.json) |
| Android device recovery test | The first run found the instrumentation APK was missing AndroidJUnitRunner. The rebuilt and verified test APK passed a 0.889 s hardware run on the Samsung. It created, backed up and restored an isolated encrypted wallet, refused to replace the existing fixture, and rejected recovery on the wrong network. [Device result](evidence/m39-android-device.json) [Runner setup](https://developer.android.com/training/testing/instrumented-tests) |
| iOS | The iOS simulator build passed on hosted macOS for revision `6c9a024`. The 34-file source ZIP passed its privacy check and matched a second build from an unpacked source checkout byte for byte. [Source package evidence](evidence/m39-ios-source.json) [Clean comparison](evidence/m39-ios-reproducibility.json) |
| Hosted CI | All nine jobs passed for revision `6c9a024` and for `4317d53` with the fixed Android instrumentation dependency. The jobs covered core and desktop tests on Windows, Linux and macOS, the Linux CLI package, Android, and the iOS simulator build. [Application checks](https://github.com/v0di/cairn-crn/actions/runs/44947401071) [Device runner checks](https://github.com/v0di/cairn-crn/actions/runs/44949639248) |
| `tools/inventory.ps1 -Audit` | No OSV matches in the 97 Windows core, 96 Linux core, 240 Windows desktop and 111 Android ARM64 Rust dependencies selected by the locked target graphs. [Windows CLI](evidence/m39-core-dependencies.json) [Linux CLI](evidence/m39-linux-dependencies.json) [Windows desktop](evidence/m39-desktop-dependencies.json) [Android Rust](evidence/m39-android-rust-dependencies.json) |
| Additional Rust targets | Zero OSV matches in 248 macOS desktop and 95 iOS Rust dependencies. The Linux desktop graph has 327 dependencies and three recorded RustSec maintenance notices in its accessibility dependency chain. [macOS](evidence/m39-desktop-macos-dependencies.json) [iOS](evidence/m39-ios-rust-dependencies.json) [Linux desktop](evidence/m39-desktop-linux-dependencies.json) |
| `tools/audit-android.ps1 -Offline` | 189 Maven coordinates. OSV returned 49 matches in the build-tool graph and zero in the application runtime and instrumentation graphs. The build-tool findings remain recorded. [Maven inventory](evidence/m39-android-maven.json) |
| Source check and script syntax | The project privacy scan found zero matches across 168 checkout files. All 15 PowerShell scripts and the three Bourne-shell build and test scripts parsed successfully. [Source scan](evidence/m39-source-privacy.json) [PowerShell syntax](evidence/m39-script-syntax.json) |

These tests exercise three chain identities locally. They do not measure public peer availability, sustained public hash participation or cross-operator network convergence. The Android development APK and iOS source ZIP have separate distribution and signing requirements.

- The Windows host reported all three firewall profiles enabled with inbound blocking by default, and Defender enabled with real-time protection and same-day signatures. The display drivers were older than vendor packages supporting those GPUs. The host inspection covered these settings and versions. [Intel UHD 620 driver](https://www.intel.com/content/www/us/en/download/776137/intel-7th-10th-gen-processor-graphics-windows.html) [NVIDIA MX110 security driver](https://www.nvidia.com/en-us/drivers/details/280053/)

## M38, Android pairing storage

- `cargo test --release --locked --offline --test phone -- --test-threads=1` passed four tests. The new test blocked the connection destination, verified the typed error and staging cleanup, then paired with a fresh invitation and reopened the wallet. Two tests timed out in the first parallel run during the Android build. Formatting and strict core Clippy passed. [Results](evidence/m38-result.log)
- The Android build compiled both native ABIs and ran JVM tests, strict release lint, and the APK, instrumented APK, and unsigned bundle tasks. The final Android package checks cover the development signature, 16 KiB alignment, machine-path scanning, and Bundletool validation. The ARM64 Rust inventory contains 111 dependencies with licence declarations and zero OSV matches at the time of the check. [Artifact checks](evidence/m38-android-artifacts.json) [Dependencies](evidence/m38-android-rust-dependencies.json)
- The initial APK used a different local development signer. The final APK was re-signed with the key whose certificate matches 0.3.4 and verified again before installation. [Upgrade checks](evidence/m38-android-upgrade.json)
- `adb install -r --no-streaming` updated the existing app in place. The Android package manager reported 0.3.5 and version code 10 afterward. The separate instrumentation APK was built. [Installation evidence](evidence/m38-android-install.json)
- The operator scanned a fresh desktop invitation with USB unplugged and confirmed that Android displayed the paired node address. The live Regtest node reported an enrollment after the update.

## M37, phone access from the desktop

- On Windows, `cargo test --manifest-path desktop/Cargo.toml --release --locked --offline` passed all 13 regular desktop tests, including the local IPv4 selection cases. With `CAIRN_TEST_BIN` set to the packaged CLI, the separate `desktop_launch_enables_pairing_even_when_the_preferred_port_is_busy` test passed. It occupied the preferred port, paired over TLS using the fallback port, read the isolated node's status, and checked rejection of a phone-issued shutdown. [Test results](evidence/m37-desktop-result.log)
- Formatting, strict Clippy, and the Windows release build passed. The desktop executable started with isolated application data and the assembled package verified 694 payload files. [Startup evidence](evidence/m37-desktop-process.json) [Package evidence](evidence/m37-desktop-package.json)

## M36, Android desktop design

- Gradle 8.14.8 ran `testDebugUnitTest`, `lintRelease`, `assembleDebug`, `assembleDebugAndroidTest`, and `bundleRelease`. All four JVM tests passed, covering QR decoding, text contrast in both themes, and exact amount formatting. The first lint run found a missing standard constructor on the custom illustration. The corrected build passed strict lint. [Build results](evidence/m36-android-result.log)
- Both Android packages contain the same Source Sans 3 font files and licence as the desktop app, and their ARM64 and x86-64 wallet libraries match the verified 0.3.3 payload. APK signature, 16 KiB alignment, and Bundletool validation passed. The 0.3.4 APK uses the same package identity and debug signer as 0.3.3. Instrumentation was packaged for device testing. [Assets and tests](evidence/m36-android-fonts.json) [Artifacts](evidence/m36-android-artifacts.json) [Upgrade checks](evidence/m36-android-upgrade.json)

## M35, wallet refresh and distribution consolidation

Windows x86-64 ran on an Intel Core i5-8265U using the pinned Rust 1.100 GNU toolchain and Java 21 with Android SDK 36 and NDK r30. Regtest, Testnet and Mainnet test nodes were bound only to loopback.

| Check | Observed result |
| --- | --- |
| `cargo test --release --locked --offline` | Thirteen core tests passed. They include six-process discovery and recovery, shorter higher-work convergence, malformed inputs and credentials, pruning and corruption checks, a reference monetary model, exact subsidy boundaries, and pending/confirmed wallet views over TLS. Re-pairing and restart used the replaced credential file. [Log](evidence/m35-core-tests.log) |
| `cargo test --manifest-path desktop/Cargo.toml --release --locked --offline` | Twelve passed, including an authenticated RPC check, picker input, backup and restoration, and a late refresh unable to repopulate a locked wallet. [Log](evidence/m35-desktop-tests.log) |
| `cargo test --manifest-path mobile/rust/Cargo.toml --release --locked --offline` | One host Rust bridge test passed. [Log](evidence/m35-mobile-tests.log) |
| `cargo fmt --manifest-path MANIFEST --check` and `cargo clippy --manifest-path MANIFEST --all-targets --locked --offline -- -D warnings` | Passed for core, desktop and shared mobile Rust crates. [Core](evidence/m35-core-clippy.log) [Desktop](evidence/m35-desktop-clippy.log) [Mobile](evidence/m35-mobile-clippy.log) |
| `tools/verify-networks.ps1 -Exe target/release/cairn-rust.exe` | One mined block on each isolated network, distinct genesis commitments, exact 50 CRN immature subsidy, cross-network rejection, and successful replay. The first harness invocation used the Regtest-only miner convenience command, and the corrected harness uses the standard miner for all three networks. [Results](evidence/m35-networks.json) |
| `tools/demo.ps1 -Exe target/release/cairn-rust.exe` | Two Regtest nodes converged, confirmed a 1 CRN payment, restored its encrypted receiver wallet, and replayed both profiles. [Results](evidence/m35-demo.json) |
| `cargo run --release --locked --offline --example fuzz -- 60` | 12,450,820 seeded mutation attempts in 60,000 ms, with no panic. The campaign covered block, transaction, wire and invitation inputs. [Counters](evidence/m35-fuzz.json) |
| `cargo run --release --locked --offline --example fuzz -- 60 NEW-DIRECTORY` | 3,424,686 seeded attempts in 60,000 ms, with no panic or oracle mismatch. The signed-spend corpus starts with a mature Regtest UTXO and tests decoded spends against the expected fee and authorization. The wire corpus exercises declared lengths and framed reads, including canonical round trips. Both campaigns were deterministic mutations without coverage guidance or sanitizers. [Counters](evidence/m35-fuzz-stateful.json) |
| `cargo run --release --locked --offline --example measure_wallet -- NEW-DIRECTORY` | 100 alternating reads per mode on loopback, with 64 coinbase UTXOs and 50 returned history entries. The old three-request path measured 31.314 ms median and 32.179 ms p95. The single request measured 10.681 ms median and 11.684 ms p95. Balances and tips were checked for every sample. This measures local RPC, not phone or internet latency. [Results](evidence/m35-wallet-measure.json) |
| `cargo run --release --locked --offline --example measure -- NEW-DIRECTORY 1000` | 20.87 blocks/s for serial empty Regtest block construction, PoW, validation and durable commits under concurrent host builds. The data file reached 2,232,320 bytes and reopened in 78.69 ms. [Results](evidence/m35-core-measure.json) |
| `tools/demo.ps1 -Nodes 5 -TransferRounds 24` | Five isolated processes ran 24 signed payment and block rounds in 645.74 seconds during concurrent host builds. The receiver restored 24 CRN and 24 confirmed entries. All profiles replayed. The aggregate sampled working set peaked at 43,753,472 bytes and the databases grew by 696,320 bytes. Relay and convergence samples include CLI process startup, polling and scheduler contention. [Samples](evidence/m35-network-measure.json) |
| Locked dependency review | Zero OSV matches for 97 Windows core, 231 Windows desktop, 107 Android ARM64 Rust, and 96 Linux CLI packages. Android's Maven audit reported 49 build-tool findings. Build-tool exposure remains an open qualification item. [Core](evidence/m35-core-dependencies.json) [Desktop](evidence/m35-desktop-dependencies.json) [Android Rust](evidence/m35-mobile-dependencies.json) [Linux](evidence/m35-linux-dependencies.json) [Maven](evidence/m35-android-maven.json) |
| Android 0.3.3 | Compiled ARM64 and x86-64 native libraries, ran JVM tests and strict release lint, produced the installation APK, instrumentation APK and unsigned AAB. Checked APK signature, 16 KiB alignment and Bundletool validation. ADB found no authorized physical Android phone. [Build](evidence/m35-android-build.log) [Artifacts](evidence/m35-android-artifacts.json) [Device check](evidence/m35-android-device.json) |
| Android with Gradle 8.14.8 | Re-ran unit tests, strict release lint and package tasks with the same verified native libraries. The rebuilt APK and unsigned AAB were byte-identical to the Desktop release files. The local comparison covers Java and Android packaging over the already-built Rust payload. [Comparison](evidence/m35-android-gradle-8148.json) |
| iOS 0.3.3 | Generated the source archive and checked project XML and package contents on Windows. Hosted macOS CI built the unsigned iOS Simulator app with Xcode. Signed device installation and QR verification were unrun. [Static check](evidence/m35-ios-static.json) [Hosted run](https://github.com/v0di/cairn-crn/actions/runs/44804238762) |
| `tools/package.ps1` and `tools/package-linux.ps1` | Built Windows GNU and static Linux musl CLI binaries twice in separate source and target directories. The same-host binary comparison matched independently for each operating system. The manifests covered 339 Windows and 297 Linux payloads. [Windows](evidence/m35-windows-package.json) [Windows comparison](evidence/m35-windows-reproducibility.json) [Linux](evidence/m35-linux-package.json) |
| `CAIRN_TEST_BIN=PACKAGED_BINARY cargo test --release --locked --offline --test system -- --test-threads=1` | All five system cases passed on the exact packaged Windows CLI. A first sandboxed run failed three socket cases due to Windows error 10013. The retry used approved loopback sockets. [Log](evidence/m35-packaged-system.log) |
| `tools/demo.ps1` and `tools/verify-networks.ps1 -Exe dist/cairn-windows-x64/cairn-rust.exe` | Passed the signed payment, encrypted restore, and replay demo. Also passed separate Regtest, Testnet and Mainnet mining, supply and network-isolation checks against the packaged Windows CLI. [Demo](evidence/m35-packaged-demo.json) [Networks](evidence/m35-packaged-networks.json) |
| `tools/assemble-desktop.ps1` | The executable with SHA-256 starting `6d6773bc` remained active during a six-second Windows startup probe using a disposable Regtest profile. The package scan reported zero findings, and the manifest covered 694 payloads. [Startup](evidence/m35-final-desktop-process.json) [Package](evidence/m35-desktop-package.json) |
| `cargo build --release --locked --offline` | Built the CLI from a clean Git checkout at `e2cd703` with a separate empty target directory. The resulting executable printed its command help. [Checkout proof](evidence/m35-clean-build.json) |
| `tools/test-linux-vm.ps1 -TestDiskFull` | Verified the exact Linux archive in an offline Alpine guest as UID 65534. An 8 MiB private test filesystem returned ENOSPC during backup and new profile creation. The failed backup left no destination, existing wallet and database hashes were unchanged, and replay and encrypted restore succeeded after freeing space. [Fault proof](evidence/m35-disk-full.json) |
| `tools/test-linux-vm.ps1 -TestExecutables MANIFEST -TestDiskFull -KernelOptions noapic` | The same Linux archive passed all 13 integration cases, the two-node transfer and backup demo, and the full-filesystem test. The first guest run exposed a race in the six-node test, which now waits for the recipient and the designated miner before mining. A subsequent guest boot failed before launching Cairn with a QEMU IO-APIC timer error. Another run with the guest kernel's `noapic` option completed successfully. [Guest result](evidence/m35-linux-full-tests.log) [Archive proof](evidence/m35-linux-full-runtime.json) |
| `tools/install-local.ps1 -Desktop DESKTOP -FolderName cairn` | Staged and verified 1,210 source, evidence and release files before renaming the folder to `cairn`. The copied desktop binary matched the isolated startup proof. A later file-level recheck verified 1,037 release payloads and ran the installed CLI's command help. [Desktop recheck](evidence/m35-desktop-final-verification.json) |
| Hosted CI | All nine jobs passed for source revision `45db4fc`. Core and desktop checks ran on Windows, Linux and macOS, along with the Linux CLI package, Android build and strict lint, and unsigned iOS simulator build. Two earlier Android jobs exposed an implicit Cargo cache assumption and a newly available Gradle patch. The final build locates Cargo's default cache, fetches the locked graph before remapping paths, and pins Gradle 8.14.8 to its official checksum. [Completed run](https://github.com/v0di/cairn-crn/actions/runs/44809842070) [Job evidence](evidence/m35-github-current.json) [Gradle checksums](https://gradle.org/release-checksums/) |

The ENOSPC test covers backup and new profile initialization. A failed initialization may require choosing a fresh directory after freeing space. Disk exhaustion during an active reorganisation, physical-volume failure, sustained public traffic, and multi-operator provisioning still lack current evidence. See [Release checklist](RELEASE_CHECKLIST.md) and [Economics](ECONOMICS.md).

## M34, top-bar wallet chooser

On Windows GNU, `cargo test --manifest-path desktop/Cargo.toml --locked --offline --release` passed all eleven tests. Synthetic pointer input clicked the wallet label at 1180 pixels and the compact icon at 340 pixels. The chooser test verified saved-wallet selection, creation, and entry into restoration. The encrypted-wallet and local authenticated RPC tests also passed. [Tests](evidence/m34-desktop-tests.log)

`cargo fmt --manifest-path desktop/Cargo.toml --check` and `cargo clippy --manifest-path desktop/Cargo.toml --all-targets --locked --offline -- -D warnings` passed. The Windows release built and started with the isolated Regtest profile. The release package uses the unchanged Windows dependency inventory. [Lint](evidence/m34-desktop-clippy.log) [Build](evidence/m34-desktop-build.log) [Startup](evidence/m34-desktop-process.json) [Package](evidence/m34-desktop-package.json)

## M33, desktop wallet setup and notification placement

| Check | Windows GNU result |
| --- | --- |
| `cargo test --manifest-path desktop/Cargo.toml --locked --offline --release` | Ten passed. Real encrypted wallet tests cover password checks, locked startup and refresh, encrypted backup and restore, shortcut persistence and removal, and Testnet creation from Regtest. Offscreen tests check that bottom notifications fade and leave the view heading in place at a 340-pixel viewport. [Test log](evidence/m33-final-desktop-tests.log) |
| `cargo fmt --manifest-path desktop/Cargo.toml --check` and `cargo clippy --manifest-path desktop/Cargo.toml --all-targets --locked --offline -- -D warnings` | Passed. [Lint log](evidence/m33-desktop-clippy.log) |
| `cargo build --manifest-path desktop/Cargo.toml --locked --offline --release` and `tools/assemble-desktop.ps1` | Release build ran against an isolated Regtest profile. The package uses the unchanged Windows lock inventory and passed the artifact privacy scan. Interactive placement was covered by automated rendering tests. [Build](evidence/m33-desktop-build.log) [Startup](evidence/m33-desktop-process.json) [Package](evidence/m33-desktop-package.json) |

## M31, automatic notification expiry

On Windows GNU, `cargo test --manifest-path desktop/Cargo.toml --locked --offline --release` passed all nine cases. The added test advances a deterministic clock past all three expiry thresholds. The existing suite exercises the encrypted wallet actions, compact notification rendering, and connection feedback against a temporary authenticated local Regtest endpoint. Formatting and strict Clippy passed. [Test log](evidence/m31-desktop-tests.log) [Lint log](evidence/m31-desktop-clippy.log)

`cargo build --manifest-path desktop/Cargo.toml --locked --offline --release` and `tools/assemble-desktop.ps1` produced the privacy-scanned package. Its 694 payload hashes include the startup-verified Windows executable. Expiry was verified through the automated tests. [Build](evidence/m31-desktop-build.log) [Startup](evidence/m31-desktop-process.json) [Package](evidence/m31-desktop-package.json)

## M30, Windows desktop action notifications

| Check | Result and evidence |
| --- | --- |
| `cargo fmt --manifest-path desktop/Cargo.toml --check` and `cargo clippy --manifest-path desktop/Cargo.toml --all-targets --locked --offline -- -D warnings` | Passed with Rust 1.100.0 on Windows GNU. [Lint log](evidence/m30-desktop-clippy.log) |
| `cargo test --manifest-path desktop/Cargo.toml --locked --offline --release` | Eight passed. Tests include a real authenticated loopback Regtest status response, wallet open/backup/restore notifications, and compact rendering across three views. [Test log](evidence/m30-final-desktop-tests.log) |
| `cargo build --manifest-path desktop/Cargo.toml --locked --offline --release` and `tools/assemble-desktop.ps1` | Verified startup against an isolated Windows Regtest profile and assembled a privacy-scanned release with 694 checksummed payload files. The package uses the unchanged M29 dependency lock. The button flows were covered by automated tests, with no in-window click verification for this build. [Build](evidence/m30-desktop-build.log) [Startup](evidence/m30-desktop-process.json) [Package](evidence/m30-desktop-package.json) |

## M29, Windows file and folder pickers

| Check | Result and evidence |
| --- | --- |
| `cargo fmt --manifest-path desktop/Cargo.toml --check` and `cargo clippy --manifest-path desktop/Cargo.toml --all-targets --locked --offline -- -D warnings` | Passed on pinned Windows GNU. [Lint log](evidence/m29-desktop-clippy.log) |
| `cargo test --manifest-path desktop/Cargo.toml --locked --offline --release` | Six passed. New tests verify path handling with spaces and accents and the desktop path dispatch for backing up and restoring an encrypted Regtest wallet. The restored receiving address matched the original. [Test log](evidence/m29-desktop-tests.log) |
| Windows preview | The build started on an isolated Regtest profile. The Windows open-file and new-wallet save dialogs appeared with the expected initial directory and file filter. The standalone node folder dialog was not recorded in this preview. [Observations](evidence/m29-picker-visual-check.json) |
| `tools/inventory.ps1 -Manifest desktop/Cargo.toml -Target x86_64-pc-windows-gnu -Audit` | 231 locked dependencies on the Windows target, all with licence metadata. Zero OSV matches. [Inventory](evidence/m29-desktop-dependencies.json) |
| `cargo build --manifest-path desktop/Cargo.toml --locked --offline --release` and `tools/assemble-desktop.ps1` | Windows release compiled and started. The package matched the startup executable, passed the artifact scan, and checksummed 694 payload files. [Build log](evidence/m29-desktop-build.log) [Startup](evidence/m29-desktop-process.json) [Package](evidence/m29-desktop-package.json) |

The Linux and macOS native pickers were not run on this Windows host.

## M28, native Windows desktop wallet refresh

The refresh used the pinned Windows x64 GNU toolchain from the earlier Rust candidate. Native UI checks used a disposable Regtest profile and a loopback-only phone listener.

| Check | Result and evidence |
| --- | --- |
| `cargo fmt --manifest-path desktop/Cargo.toml --check` and `cargo clippy --manifest-path desktop/Cargo.toml --all-targets --locked --offline -- -D warnings` | Passed. [Lint log](evidence/m28-release-clippy.log) |
| `cargo test --manifest-path desktop/Cargo.toml --locked --offline --release` | Four passed. All six views produced output at widths 340, 740, 810, and 1180, in both palettes across the matrix. Checks also cover desktop card visibility, balance masking, fixed-point conversion and a white QR quiet zone at 125% scale. An early build clipped the last dashboard card. The fix caps the scroll content and assigns explicit widths to those columns. [Test log](evidence/m28-release-tests.log) |
| Native Windows preview | Confirmed a Regtest pairing dialog with a visible QR and expiry timer, and a mining panel with a reward address, count and action. The preview surfaced confusing duplicate-start feedback. The final app checks for an already-running selected node before launching a process. [Observations](evidence/m28-ui-visual-check.json) |
| `cargo build --manifest-path desktop/Cargo.toml --locked --offline --release` and `tools/assemble-desktop.ps1` | Built the remapped Windows executable, launched it on the existing isolated Regtest fixture, scanned the package, and generated the SHA-256 manifest. The dependency lockfile is unchanged from the M26 Windows inventory. [Build](evidence/m28-release-build.log) [Startup](evidence/m28-release-desktop-process.json) [Package](evidence/m28-desktop-package.json) |

Physical phone scans and rebuilt macOS and Linux desktop packages are outside this refresh's validation. The desktop dependency inventory is carried forward from the unchanged Windows lockfile.

## M27, Linux x86-64 CLI archive

The candidate was cross-built on Windows x64 with pinned Rust 1.100.0, the bundled LLD and the previously checksum-verified NDK LLVM clang. The ring C build used headers from the verified Debian musl-dev package. Rust's target supplied the statically linked runtime. [Debian musl-dev checksum](https://packages.debian.org/trixie/amd64/musl-dev/download)

| Check | Result and evidence |
| --- | --- |
| `tools/inventory.ps1 -Target x86_64-unknown-linux-musl -Audit` | 96 target-selected Rust dependencies, zero OSV matches. [Inventory](evidence/m27-linux-dependencies.json) |
| `tools/package-linux.ps1` | Two clean source copies produced the identical x86-64 ELF executable. LLVM readelf found no interpreter or dynamic library requirements. The staging privacy scan found no matching paths or secrets. [Package evidence](evidence/m27-linux-package.json) |
| Outer and inner archive verification | 297 internal file hashes matched, including the executable and demo script. Both have mode 0755. Outer SHA-256 and archive format were independently checked. [Archive evidence](evidence/m27-linux-archive-check.json) |
| `cargo test --release --locked --offline --test system` | Five Windows system tests passed with Cargo's binary, then passed again with `CAIRN_TEST_BIN` pointing to the unpacked Windows release. [Build binary](evidence/m27-windows-system.log) [Packaged binary](evidence/m27-windows-package-system.log) |
| `cargo fmt --check` and `cargo clippy --locked --offline --test system -- -D warnings` | Passed on Windows. [Clippy log](evidence/m27-clippy.log) |
| `bash tools/demo-linux.sh WINDOWS-CLI` | On Windows, the shell flow ran two independent Regtest nodes, relayed and mined a 1 CRN payment, restored the encrypted backup, verified the balance and replayed both chains. [Demo evidence](evidence/m27-shell-demo-windows.json) |
| `cargo test --release --locked --offline --target x86_64-unknown-linux-musl --no-run --tests` | Cross-compiled the consensus, model, phone and system integration executables. |
| `tools/test-linux-vm.ps1 -Qemu QEMU -QemuPrefix @('-L', FIRMWARE) -Kernel KERNEL -Initramfs INITRAMFS -TestExecutables MANIFEST -TimeoutSeconds 420` | The real archive ran in a checksum-verified Alpine 3.23.8 guest with kernel 6.18.60, using QEMU 11.1.3 TCG on Windows. Its 297 payload hashes passed inside the guest. The Regtest demo transferred exactly 1 CRN, restored the encrypted backup, and replayed both chains. All 13 tests passed, including six-process recovery, partition convergence on a shorter higher-work branch, secure pairing, pruned history and reorganisation checks. [Guest results](evidence/m27-linux-tests.log) [Archive binding](evidence/m27-linux-runtime.json) |
| Regular-user Linux rerun | The guest verified UID 65534, then passed all 13 tests and the full demo against the same archive. The first regular-user attempt hit the boot image's mode-0700 root directory. The test harness now opens traversal of the guest root before dropping privileges. [Regular-user results](evidence/m27-linux-unprivileged-tests.log) [Archive binding](evidence/m27-linux-unprivileged.json) |

The Linux tests used an offline guest and in-memory storage. They establish Linux CLI runtime behavior. Physical-disk failure, sustained multi-host load and the Linux desktop GUI still require qualification.

## M26, Rust 0.3

The tests ran on Windows x64 on an Intel Core i5-8265U with Rust 1.100.0 GNU, using isolated Regtest and Testnet profiles. The Android host build used Java 21, SDK 36 and NDK r30 `30.0.16248370`. No public network was involved.

| Check | Result and evidence |
| --- | --- |
| `cargo test --release --locked --offline` | 13 passed. Four deterministic consensus cases, one independent outpoint model, three TLS/history tests and five system cases, including a six-process transaction, bootstrap loss, reorg, restart and replay. [Log](evidence/m26-core-tests.log) |
| `cargo test --release --locked --offline --manifest-path desktop/Cargo.toml` | Two passed at compact and desktop widths, including exact decimal conversion. The release executable stayed running through a three-second startup probe. [Tests](evidence/m26-desktop-tests.log) [Process probe](evidence/m26-desktop-process.json) |
| `cargo test --release --locked --offline --manifest-path mobile/rust/Cargo.toml` | One host bridge test passed, including safe handling of closed and invalid bridge handles. [Log](evidence/m26-mobile-bridge-tests.log) |
| `cargo fmt --manifest-path MANIFEST --check` | Core, desktop and mobile manifests passed. [Log](evidence/m26-format.log) |
| `cargo clippy --manifest-path MANIFEST --all-targets --locked --offline -- -D warnings` | Core, desktop and mobile passed with warnings denied on Windows. [Combined log](evidence/m26-clippy.log) |
| `cargo run --release --locked --offline --example fuzz -- 30` | 2,498,088 seeded block, transaction, wire and invitation mutations in 30,000 ms. No panic. [Counters](evidence/m26-fuzz.json) |
| `tools/test-profile-migration.ps1` | Five archived blocks, legacy-format rejection with original profile retained, wallet address equality and four confirmed history entries. Exact spendable balance was 10,000,000,000 grains, or 100 CRN. [Evidence](evidence/m26-profile-migration.json) |
| `tools/demo.ps1` | Two real loopback nodes reached the same height-five tip. The restored wallet showed exactly 1 CRN spendable and one confirmed payment. Both profiles passed independent replay. [Evidence](evidence/m26-demo.json) |
| `verify-m25-legacy.mjs` from the migration workspace, with Node 26.13.1 and the packaged 0.3 executable | The Rust wallet recovered the legacy encrypted key. Eight blocks synchronised from legacy to Rust and two from Rust to legacy. The final archival replay verified eleven records including genesis. [Evidence](evidence/m26-legacy-compatibility.json) |
| `cargo run --release --locked --offline --example measure -- NEW-DIRECTORY 1000` | 15.57 serial empty Regtest blocks per second, 2,232,320 database bytes, 8,880,128 bytes sampled peak working set, and 87.63 ms reopen. The workload covers construction, PoW, validation, and durable commit, with concurrent builds on the host. Reopen matched the stored digest. [Evidence](evidence/m26-benchmark.json) |
| Rust `tools/inventory.ps1 -Audit` | 0 OSV matches across 110 core, 230 Windows desktop and 107 Android ARM64 Rust dependencies. [Core](evidence/m26-core-dependencies.json) [Desktop](evidence/m26-desktop-dependencies.json) [Mobile](evidence/m26-mobile-rust-dependencies.json) |
| Android `tools/audit-android.ps1 -Offline` | 188 Maven coordinates, 49 OSV matches in the build graph and none in the app runtime or instrumentation. The build-tool exposure remains recorded in the source review. [Inventory](evidence/m26-android-maven.json) |
| Android Maven licence metadata | All 56 runtime coordinates had a licence declaration in their verified POM or its parent. [Licence inventory](evidence/m26-android-runtime-licences.json) |
| Windows core `tools/package.ps1` | Two clean same-host builds produced identical 3,869,184-byte executables. SHA-256 `0c69aed17f6a7e99b0666ffe6cda7368f2bad430af35dfdee0b327df11184730`. [Evidence](evidence/m26-reproducibility.json) |
| Windows `tools/assemble-desktop.ps1` | Privacy scan passed and the package checksummed 691 payload files. Startup and offscreen rendering were tested. [Evidence](evidence/m26-desktop-package.json) |
| Android `tools/build-android.ps1 -Ndk PATH -Offline` | The final ARM64/x86-64 build passed release lint with warnings treated as errors and both JVM QR tests. It built the debug APK, unsigned AAB and instrumented test APK. [Build log](evidence/m26-android-abi-build.log) |
| Android `tools/verify-android.ps1 -Ndk PATH -BundleTool JAR` | Passed the artifact privacy scan, six native ELF libraries per artifact, 16 KiB ELF and APK alignment, debug APK signature, bundle validation and 16 KiB bundle configuration. [Artifact checks](evidence/m26-android-artifacts.json) |
| Android clean Gradle bundle comparison | A fresh Java and bundle build with the same staged Rust libraries produced the identical unsigned AAB. This comparison does not cover rebuilding the Rust libraries or changing build hosts. [Evidence](evidence/m26-android-reproducibility.json) |
| iOS `tools/package-ios-source.ps1` | Static XML and C-header checks succeeded. Two 34-file source builds passed the artifact scan and produced the identical ZIP. Xcode and an iOS device were unavailable on Windows. [Evidence](evidence/m26-ios-source.json) |

Android instrumentation compiled. The software emulator never became available to ADB and there were no authorized physical devices. Camera capture, device UI and real-phone Wi-Fi pairing remain unverified. The Windows host test exercised the same shared Rust wallet against a real TLS node. Linux and macOS CI is supplied and unrun here. The prior live installations were retained. Machine-local build logs stay in the workspace. The Desktop copy carries result excerpts.

## M25, prior candidate

Validation runs and scope are tracked under `evidence/`. The development platform is Windows x64 on an Intel Core i5-8265U. Rust 1.100.0 uses its bundled GNU linker and the verified w64devkit 2.10.0 assembler/import tools. Mainnet, Testnet and Regtest identities remain separate.

The initial cross-backend check restored a legacy Testnet encrypted backup in Rust, unlocked the restored envelope in the old wallet, synced eight blocks from the legacy Testnet node, relayed two Rust-mined blocks back to it and replay-verified all 11 records including genesis. See `evidence/legacy-compatibility.json`.

`cargo test --release --locked --test system` passed five cases after the shared-IP reconnect fix. The cases exercised five Regtest nodes plus a fresh sixth process, bootstrap loss, relayed transfers and independently computed balances, crash/restart, wallet restoration and archival replay. They also exercised TCP convergence to an 8-block branch ahead of a 20-block branch on work, invalid signatures, conflicting spends, pruning, and malformed transport/authentication. Earlier in the milestone the six-process test timed out. The repair scopes outbound retry by socket address and preserves independent inbound cooldown. See `evidence/system-tests.log`.

`cargo test --release --locked` passed the four committed consensus cases and five system cases. A separate model test adjudicated every outpoint and the total issuance across 48 state transitions, including signed transfers and repeat spends. Two desktop tests passed for exact decimal conversion and offscreen rendering at 340 and 810 pixels.

`cargo run --release --locked --example fuzz -- 30` exercised 749,868 transaction inputs, 750,948 block inputs and 750,129 wire inputs in 30.007 seconds after the frame allocation changes. The final campaign completed with no panic. The fuzz code embeds its seed corpus. This was a deterministic mutation campaign with no sanitizers or coverage-guided engine. The earlier 30-second run processed 3.46 million inputs.

`cargo run --release --locked --example measure -- NEW-DIRECTORY 5000` measured 16.2 single-threaded empty-Regtest block construction, mining, validation and durable commits per second during concurrent builds. The database occupied 8,916,992 bytes, sampled peak working set was 15,372,288 bytes, and reopen took 51.9 milliseconds. Reopened state matched the stored digest. Workload and concurrency differ from the former implementation's measurements. See `evidence/measurement.json`.

The core inventory recorded 65 locked registry dependencies and no OSV advisory matches. The Windows desktop selection also returned no matches across 198 registry dependencies. The all-platform desktop graph had three Linux dependency maintenance notices. The package logs retain exact inventories and consult [RustSec](https://rustsec.org/advisories/).

Two clean Windows core builds produced the same 2,458,624-byte executable, SHA-256 `6612f26c0a0a550d5189ae19d5fee286a874c25282d13a68b875d51f5a348252`. The 209-file package passed the artifact privacy scan. The package command was `./tools/package.ps1` using the Windows GNU environment in [BUILD.md](BUILD.md). The packaged executable repeated the working Testnet/backup round trip. See `evidence/core-reproducibility.json`, `evidence/core-package.json` and `evidence/packaged-legacy-compatibility.json`.

The initial desktop executable exposed local build paths in its strings. The packaged build remapped both the source and registry directories, stripped symbols, and set the PE timestamp flag. It passed the source-path scan and launched as a Windows process. The desktop distribution has 579 checksummed payload files. Desktop byte-for-byte reproduction was not tested. See `evidence/desktop-process.json` and `evidence/desktop-package.json`.

Tests run entirely on local test data. Source code and supported release commands use Rust or PowerShell. The legacy compatibility check used the existing Node installation as the second implementation.

The Windows computer-use helper timed out at `list_windows` after retry and session reset. Desktop rendering tests and compilation are separate from physical Windows UI verification. Linux and macOS CI jobs are configured. Full-volume ENOSPC, archival recovery over a multi-host network and public operating qualification remain open. The previous milestone did not include the new phone workflows.

## Wallet workspace 0.5.0

Native candidate paths and build instructions are in [clients/README.md](clients/README.md). The work ran on Windows x64 with Rust 1.100.0, the Windows GNU target, JDK 21, Android SDK 36, and Android NDK r30. TCP checks used isolated Regtest profiles.

| Check | Command and result |
| --- | --- |
| Windows core | `cargo test --locked --offline --all-targets --target x86_64-pc-windows-gnu` with developer debug symbols disabled and loopback TCP permitted. Nineteen tests passed. They covered six-process synchronization, the shorter higher-work fork, corruption guards, signed payments through pinned TLS, recovery from an earlier encrypted envelope, and interrupted broadcast recovery. The first sandboxed TLS run failed with `phone-connect`. See `evidence/workspace-core-regtest.log`. |
| Windows desktop source and rendering | Strict Clippy passed. `cargo test --manifest-path clients/desktop/Cargo.toml --locked --offline --release --target x86_64-pc-windows-gnu` passed all three tests. These cover exact atomic amounts and privacy, bounded QR image decoding, and offscreen rendering at 358 and 1,220 pixels in both themes. See `evidence/workspace-desktop-release.log`. |
| Android package | `CAIRN_WORKSPACE_CLIENT=1` with `tools/build-android.ps1 -Offline -Ndk var/android-ndk-r30 -Destination dist/Cairn-Workspace-Android-0.5.0` built arm64 and x86-64, ran the JVM test, passed strict release lint, and verified the debug signature and 16 KiB APK alignment. Lint initially found an API too new for Android 29 and missing Android 12 data-extraction rules. See `evidence/workspace-android-final.log`. |
| Android signing and upgrade | Android rejected the first upgrade because the SDK's current development certificate was different. The candidate was signed with the existing developer certificate, verified again, and installed in place. No application data was cleared. The first test fixture expected the incorrect-password error for a one-byte password. The core correctly returned the minimum-length error. The fixture was corrected to test both cases. |
| iOS source package | `./tools/package-wallet-workspace.ps1 -Platform iOS-source` created the source archive. Windows verified 44 manifest entries, two plists, the shared scheme, and the app icon reference. The package privacy scan returned zero findings. See `evidence/workspace-ios-static.json`. |
| Hosted validation | GitHub accepted the source into the private candidate branch. It blocked the Xcode job before runner allocation because of the account's payments or spending-limit setting. This was a hosted execution blocker. The [run](https://github.com/v0di/cairn-crn/actions/runs/45025658157) and `evidence/workspace-ios-ci.json` retain the result. |
| Native bridge | `cargo test --manifest-path mobile/rust/Cargo.toml --locked --offline --target x86_64-pc-windows-gnu` passed both tests. See `evidence/workspace-mobile-bridge.log`. |
| Android device | After re-signing with the original development key, `adb install -r` succeeded. `adb shell am instrument -w -e class org.cairn.wallet.WorkspaceWalletTest org.cairn.wallet.rustdev.test/androidx.test.runner.AndroidJUnitRunner` passed its isolated device test. Android reported version 0.5.0. See `evidence/workspace-android-device-final.log`. |
| Windows native startup and package | The final release executable opened a Windows window using `--data-dir` and an isolated profile. The window appeared after 3.30 s in one run and the subsequent sampled working set was 114,130,944 bytes. `tools/package-wallet-workspace.ps1 -Platform Windows` created a 426-file payload with a bill of materials and zero privacy scan findings. The directory includes a checksum manifest. See `evidence/workspace-desktop-runtime.json` and `evidence/workspace-windows-package.log`. |
| Windows dependencies | `tools/inventory.ps1 -Manifest clients/desktop/Cargo.toml -Target x86_64-pc-windows-gnu -Audit` checked declared licences and queried OSV for the 236 locked Windows packages. OSV returned zero matches. See `evidence/workspace-windows-dependencies.json`. |

With the unoptimized Windows build, `cargo run --locked --offline --target x86_64-pc-windows-gnu --example measure_wallet -- <new-directory>` measured an authenticated loopback refresh of one wallet with 64 Regtest rewards and 50 history rows. Over 100 samples, the combined request took 22.02 ms median and 27.52 ms p95. The three-request path took 44.01 ms median and 55.15 ms p95. See `evidence/workspace-wallet-measure.log`. This measures node queries on this host.

The Android archive check also verified the reviewed native libraries, their 16 KiB segment alignment, both ABIs, and the absence of private file types and machine paths. Bundletool validation was unavailable. The Windows payload, matching-signer APK, and iOS source archive were copied to the dedicated Desktop candidate directory and checked against their source checksums.

Default-client promotion and removal of the previous presentation sources are pending. Xcode compilation, iPhone runtime validation, and broader camera, visual, and accessibility checks remain open. Desktop QR input supports PNG, JPEG, and paste. Webcam input and standalone raw-endpoint pairing are open. Payment review and password authorization currently share a screen. Notification read state is session-local. The node interface provides confirmed history, aggregate pending balance, and block timestamps on updated nodes. Counterparty history, complete historical fee data, and wallet-history synchronization progress are unavailable from the current node interface.

## Wallet interface 0.6.0 and Testnet reconnection

Checks ran on Windows x64 with Rust 1.100.0 and the Windows GNU target. Android used JDK 21, Android SDK 36, and NDK r30.

- `cargo test --release --locked --offline --target x86_64-pc-windows-gnu` passed 22 tests. The Testnet regressions exercise a wallet opened before node startup, a clean restart with new RPC credentials, wrong-network rejection, and saved TLS pairing on a reopened workspace. The six-process sync and higher-work reorganization tests passed. Formatting and `cargo clippy --release --locked --offline --target x86_64-pc-windows-gnu --all-targets -- -D warnings` passed. See `evidence/ledger-testnet-core.log`.
- `tools/verify-networks.ps1 -Exe var/ui/x86_64-pc-windows-gnu/release/cairn-rust.exe` mined and replayed one block on each of three isolated loopback chains. The complete CLI mining commands took 97 ms on Regtest, 97 ms on Testnet, and 128 ms on Mainnet. Each measurement includes process and RPC overhead and is a single sample. Initial work was 16, 256, and 65,536 respectively. See `evidence/ledger-testnet-mining.json`.
- The new Windows wallet built and passed strict Clippy and both tests using `--manifest-path wallet-ui/desktop/Cargo.toml --release --locked --offline --target x86_64-pc-windows-gnu --features visual-fixtures`. Native screenshots verified the unlock form at 1,024 × 768 in light mode and 420 × 740 in dark mode. See `evidence/ledger-no-padlock-desktop.log`.
- After rebuilding both Rust Android ABIs, `mobile/android/gradlew.bat -p wallet-ui/android --offline --no-daemon --max-workers=2 assemblePreviewDebug assembleLiveDebug lintLiveRelease` passed. The APK signature and the exact rebuilt native libraries were verified. The APKs exclude the retired lock assets. Android device execution is pending. See `evidence/ledger-testnet-android.log`.

## Wallet 0.6.1 and node qualification

The Windows tests used Rust 1.100.0 and the x86-64 GNU target on an Intel Core i5-8265U host with eight logical processors. Node activity and mining used isolated profiles and loopback. Android used JDK 21, Android SDK 37, NDK r30, AGP 9.5.2, and Gradle 9.9.2.

| Check | Result |
| --- | --- |
| `cargo test --release --locked --offline --target x86_64-pc-windows-gnu` | 25 passed. New cases cover future-block reconsideration over TCP, a corrupt but structurally valid owner-index record, and leaving the active node selected when a saved alternative is offline. |
| Core formatting and strict Clippy | Passed. Clippy used `--release --locked --offline --all-targets --target x86_64-pc-windows-gnu -- -D warnings`. See `evidence/wallet-polish-core-final.log`. |
| `tools/verify-networks.ps1 -Exe var/ui/x86_64-pc-windows-gnu/release/cairn-rust.exe` | Independently mined, shut down, and replayed one block on each network. The admin interface rejected foreign networks. See `evidence/wallet-polish-networks.json`. |
| `tools/demo.ps1 -Exe var/ui/x86_64-pc-windows-gnu/release/cairn-rust.exe -Nodes 5 -TransferRounds 24` | All nodes converged at height 28 and independently replayed their data. The receiver held exactly 24 CRN, including after restoring the encrypted backup. The run took 427 seconds with other build and validation work active. Peak sampled aggregate working set was 41.8 MiB. Aggregate database growth was 680 KiB. See `evidence/wallet-polish-demo.json`. |
| `tools/test-peer-churn.ps1 -Exe var/ui/x86_64-pc-windows-gnu/release/cairn-rust.exe -Connections 1500` | 1,500 completed connections with an additional 40 stalled connections. The node shut down cleanly and the chain independently replayed. Private memory after idle was 1,191,936 bytes. See `evidence/wallet-polish-churn.json`. |
| `fuzz.exe 60 NEW-DIRECTORY` | 1,458,041 wire, invitation, block and transaction inputs in 60.048 seconds with no crash. The executable is the locked `examples/fuzz.rs` target. See `evidence/wallet-polish-fuzz.json`. |
| `measure_wallet.exe NEW-DIRECTORY` | Loopback with 64 outputs, 50 history entries and 100 samples per mode. Combined request median 70.5 ms and p95 138.7 ms. Separate calls took 204.1 ms median and 335.9 ms p95. Other builds and validation ran concurrently. See `evidence/wallet-polish-wallet-performance.json`. |
| `tools/inventory.ps1 -Audit` for the core and `wallet-ui/desktop` locks | 97 core and 236 Windows wallet dependency versions with licence declarations and zero OSV matches. See `evidence/wallet-polish-core-dependencies.json` and `evidence/wallet-polish-desktop-dependencies.json`. |
| Windows desktop release and fixtures | The release fixture build, strict Clippy and both tests passed. Native screenshots covered light and dark password dialogs, the lock screen, narrow overview and narrow payment review. Windows extracted the mountain from the executable's icon resource. See `evidence/wallet-polish-desktop-tests.log` and `evidence/wallet-polish-icon.json`. |
| Rust mobile bridge | `cargo test --manifest-path mobile/rust/Cargo.toml --release --locked --offline --target x86_64-pc-windows-gnu` passed both tests. The same manifest passed formatting and strict Clippy. See `evidence/wallet-polish-mobile-bridge.log`. |
| Linux CLI and full disk | Cross-compiled a static x86-64 musl executable, checked ELF headers, and ran `tools/test-linux-vm.ps1 -TestDiskFull` in an offline Alpine guest as an unprivileged user. The two-node demo transferred 1 CRN, restored the encrypted backup, and replayed both profiles. Full-disk backup and initialization refused incomplete writes, preserved the original wallet and chain, and permitted restoration after space was recovered. See `evidence/wallet-polish-linux-runtime.json`. |
| Normal Windows launch | The production wallet opened in 1,330 ms using a fresh profile and shut down cleanly. The production binary rejects the fixture entry point. Both distributable executables passed the machine-path and secret scan. See `evidence/wallet-polish-windows-release-smoke.json`. |
| Android compilation, lint and tests | `wallet-ui/android/gradlew.bat -p wallet-ui/android --no-daemon --no-build-cache --max-workers=2 assemblePreviewDebug assembleLiveDebug testLiveDebugUnitTest lintLiveRelease bundleLiveRelease` completed successfully. The fresh lint run used warnings as errors, and both JVM tests passed. The APK and AAB target Android 17. |
| Android Maven dependencies | The final OSV check covered 179 distinct versioned Maven coordinates. Guava was updated to 33.7.2-android and Commons Lang to 3.22.0. No advisory matched an Android runtime dependency. One moderate advisory, GHSA-r937-wjx7-w2jp, remains in AGP's build-only Kotlin Gradle plugin. This client has no Kotlin source and the build cache is disabled. See `evidence/wallet-polish-android-dependencies-patched.json`. [Guava release](https://github.com/google/guava/releases/tag/v33.7.2), [Commons Lang releases](https://commons.apache.org/proper/commons-lang/changes.html), [Kotlin security fixes](https://www.jetbrains.com/privacy-security/issues-fixed) |
| Android archive integrity | `tools/verify-android.ps1 -Ndk var/android-ndk-r30 -Directory var/qa-android-app-final-061 -BundleTool var/bundletool-all-1.18.3.jar -Evidence evidence/wallet-polish-android-artifacts.json` verified the debug APK signature and the unsigned release bundle, including both native ABIs and 16 KiB alignment. Both Rust libraries in the APK have the exact hashes of the reviewed native builds. See `evidence/wallet-polish-android-artifacts.json`. |

The JSON verification records contain no operator paths. Raw build logs and capture files are retained locally. These loopback and isolated VM runs leave external operation, long-running resource use, and peer reachability on a public network unmeasured. This run covers the Linux CLI, Windows desktop, and Android build outputs. Physical Android runtime validation is open. No authorized phone was visible over ADB, and this Windows host lacks a working Android Emulator hypervisor. The Windows executables are unsigned and the AAB requires release signing. The check includes no macOS or iOS runtime results.

### Delivery verification

- Source revision `9a133856ea141985dc40d3b7c89a3e659ee5ca6e` was pushed to the private GitHub branch and verified against the remote ref. The Desktop export compared 294 tracked source files to the source archive and checked all 734 package entries. The installed Windows executable opened in 3,021 ms under an isolated profile and shut down cleanly. The launcher points to that verified executable. A signed-in browser is needed to view the private repository.
- `tools/package.ps1 -Inventory evidence/wallet-polish-core-dependencies.json` produced identical CLI executables from two independent source copies and target directories on this host. Both builds produced SHA-256 `68f710d930a48da73893705a0403276faf1bfae277a97cd0234e84373566adcf`. This comparison used the standalone packaging recipe.
- A clean indexed checkout and the same locked Windows desktop build command succeeded with a shared dependency cache. Its hash differed from the delivered desktop executable. Inspection found that the same root remap left the nested checkout directory in the diagnostic paths of the comparison build. The delivered executable uses the intended `/cairn` paths. See `evidence/wallet-polish-clean-checkout.json` and `evidence/wallet-polish-core-reproducibility.json`.
- The separate operator desktop client passed formatting and strict Clippy. Its 19 ordinary tests passed with local socket access. Both hardware and packaged-node tests passed separately using `--ignored`. The node test verified phone access when the preferred port was occupied. The GPU test verified CPU parity across the supported networks and nonce boundaries. One diagnostic batch of 524,288 hashes took 493.4 ms on the CPU and 123.6 ms on the NVIDIA GeForce MX110. These timings describe one test on this host.
- GitHub Actions did not allocate runners for this commit. The iOS job annotation cites account billing or the spending limit. Local validation results are recorded above. [Private CI run](https://github.com/v0di/cairn-crn/actions/runs/45097457628)

## Wallet 0.6.2

- On Windows, `cargo clippy --manifest-path wallet-ui/desktop/Cargo.toml --locked --offline --release --target x86_64-pc-windows-gnu --all-targets --features visual-fixtures -- -D warnings` passed. The corresponding release test command passed all six ordinary checks. The new regressions cover the stale node snapshot, active-wallet reselection, and idle locking in place.
- Both desktop tests marked for hardware or loopback ran separately. The node test launched an isolated Regtest profile through the packaged CLI, used its expiring invitation to establish a real TLS phone session, mined two blocks on the CPU, verified that the paired session saw height two, and requested shutdown. The other test used an NVIDIA GeForce MX110 and verified GPU and CPU parity across the supported networks and nonce boundaries.
- The Windows wallet inventory checked 245 locked dependency versions with declared licences and reported zero OSV matches. See `evidence/wallet-compact-desktop-dependencies.json`.
- For Android, `tools/build-android.ps1 -Ndk var/android-ndk-r30 -Offline -NativeOnly -Destination var/android-jni-wallet-compact` built both Rust ABIs. With that native output selected, the checksum-pinned Gradle build passed `assemblePreviewDebug assembleLiveDebug testLiveDebugUnitTest lintLiveRelease bundleLiveRelease`. Two JVM tests passed. The strict lint pass followed removal of per-draw icon geometry allocation.
- The Android APK and unsigned AAB passed package inspection, signature and alignment checks where applicable, and bundletool validation. OSV checked 179 Maven coordinates. The application runtime had no advisory matches. The Kotlin Gradle plugin advisory remains in the build graph with build caching disabled. See `evidence/wallet-compact-android-artifacts.json` and `evidence/wallet-compact-android-dependencies.json`.
- Native Windows screenshots were captured at regular and 420-pixel widths. The final captures verified that the pairing dialog shows its Close button below the QR, the history dialog fits the full transaction ID, and the three payment actions fit the narrow overview. Both themes, the centered unlock and wallet dialogs, and the node launch form were captured with synthetic data.
- The revised Windows preview and distribution binary use the locked release profile with `cargo rustc --release --target x86_64-pc-windows-gnu -- -C codegen-units=8` for the wallet crate. Only the preview adds `--features visual-fixtures`. The Windows CLI uses the ordinary locked release build.
- The Android dependency graph matched all 263 resolved scope entries from the advisory scan after the final UI changes. Both APK native libraries matched the compiled Rust outputs. ADB reported an offline emulator and no authorized phone. No on-device Android test or iOS runtime test ran for 0.6.2.
- `tools/verify-networks.ps1 -Exe var/ui/x86_64-pc-windows-gnu/release/cairn-rust.exe` verified separate Regtest, Testnet, and Mainnet genesis identities, mined one block on each isolated chain, rejected cross-network administration, and replayed all three profiles. The two operator checks also passed again against the rebuilt CLI. See `evidence/wallet-compact-networks.json`.

## Wallet 0.6.3

- Windows strict Clippy passed for all wallet targets with the visual fixture feature. The packaging and preview builds use the locked Windows GNU release profile.
- Android rebuilt the live APK, preview APK, and unsigned release bundle. Both JVM tests and strict release lint passed. The Android runtime dependency graph is the same as 0.6.2. The updated Windows lockfile has 245 audited dependency versions with zero OSV matches.
- The first preview found a header constraint issue on narrow windows. The replacement gives the read-only status a fixed-width area with a label and a solid connection dot. Native fixtures verified the corrected header at 420 and 980 pixels and verified network switching controls on the Network page. The captures contain synthetic wallet data.
- The final Android archive verification checked API 37 build 21, signature, 16 KiB alignment, the exact Rust libraries for both ABIs, and bundletool validation. The application runtime depends on the same scanned coordinates. The offline emulator was the only ADB entry. See `evidence/wallet-063-android-artifacts.json`.
- The Desktop export compared 304 source files and all 750 package hashes. The installed wallet opened and closed in an isolated profile. The launcher points to the verified executable. Release source revision is a6fd1157182120db49460b5495607b33070dbe67.

## Wallet 0.6.4 icon update

Windows x64 with Rust 1.100.0 used the Rust toolchain’s bundled GNU linker and external GNU windres. The Android build used JDK 21.0.13, Gradle 9.9.2, SDK 37, and Build Tools 36.0.0.

- `cargo fmt --manifest-path wallet-ui/desktop/Cargo.toml -- --check` and `cargo clippy --manifest-path wallet-ui/desktop/Cargo.toml --locked --offline --release --target x86_64-pc-windows-gnu --all-targets --features visual-fixtures -- -D warnings` passed. The release tests with the same manifest, target, and feature passed seven tests. The two hardware and operator cases are ignored by default. Running `operator::tests::starts_configured_node_pairs_mines_and_stops` with `--exact --ignored` and `CAIRN_TEST_BIN` set to the verified packaged CLI passed in 8.73 seconds. Physical GPU execution was skipped.
- `cargo rustc --manifest-path wallet-ui/desktop/Cargo.toml --locked --offline --release --target x86_64-pc-windows-gnu -- -C codegen-units=8` built the production Windows wallet. The fixture build added `--features visual-fixtures` and `-C opt-level=1`. All three launcher files matched an isolated regeneration through `wallet-ui/desktop/render-app-icon.ps1`.
- The 16 desktop glyphs produced distinct visible rasters for each tested combination of 16, 18, and 21 logical points with 1×, 1.25×, 1.5×, and 2× displays. The two clients' code points were checked against 17 Phosphor Fill definitions. The Windows icon contains ten sizes from 16 to 256 pixels. The Android adaptive launcher paths were matched against the project’s mountain SVG. [Icon evidence](evidence/wallet-064-icon-assets.json)
- Gradle passed `assemblePreviewDebug assembleLiveDebug testLiveDebugUnitTest lintLiveRelease bundleLiveRelease walletDependencyAudit` using the locked toolchain, the offline cache, and the wallet inventory init script. Both unit tests passed. The debug APK and unsigned AAB include the same Phosphor font and licence. Package identity, APK signature, 16 KiB alignment, and bundletool validation passed. The delivered test APK was re-signed with the existing Cairn debug key and verified against the certificate of the previous APK. No authorized physical device or booted test emulator was available. [Android build](evidence/wallet-064-android-build.json) [Android archive checks](evidence/wallet-064-android-artifacts.json)
- OSV returned zero matches for 245 resolved Rust packages. The Android graph matched all 263 previously reviewed scope/version rows. [Windows inventory](evidence/wallet-064-desktop-dependencies.json) [Android inventory](evidence/wallet-compact-android-dependencies.json)
- Five native fixture captures checked the wide and narrow overview, transaction details, pairing, and unlock. Packaging verified 753 payload files and reported zero findings from the package privacy scanner. Desktop delivery verified 306 tracked files and all 753 payload hashes. The installed wallet opened from an isolated profile in 3639 ms and closed cleanly. [Delivery evidence](evidence/wallet-064-desktop-delivery.json)

## Wallet 0.6.5 node lifecycle and mining

The host used Windows x64, Rust 1.100.0 GNU, JDK 21.0.13, SDK 37, Build Tools 36.0.0, and Android NDK r30. Tests used local loopback connections and disposable profiles.

- The core release suite passed all 25 tests. This includes work-based reorgs, authentication, peer timing, wallet recovery, storage corruption handling, and Testnet late start and restart. Commands: `cargo clippy --locked --offline --release --target x86_64-pc-windows-gnu --all-targets -- -D warnings` and `cargo test --locked --offline --release --target x86_64-pc-windows-gnu`.
- The desktop release tests passed seven ordinary checks. The two separately invoked ignored tests passed. The operator test issued a phone invitation, mined two Regtest blocks, stopped and restarted the node, removed it and reopened the preserved database. The hardware test compared the GPU scanner against CPU vectors on the three networks. [Special checks](evidence/wallet-065-special-tests.json)
- `tools/verify-networks.ps1` launched a primary and a bootstrap follower per chain. All three mined and verified the first block, agreed after syncing via a local hostname, rejected another administrative network, shut down, and replayed both ledgers. The sample follower sync times were 1,185 ms for Regtest, 681 ms for Testnet, and 68 ms for Mainnet. These single-block loopback samples include CLI and polling overhead. [Network evidence](evidence/wallet-065-network-verification.json)
- `tools/demo.ps1 -Nodes 5 -TransferRounds 6` verified six signed payment rounds and restored 6 CRN from backup. All five profiles replayed. [Five-node demo](evidence/wallet-065-five-node-demo.json)
- The stateful mutation campaign ran for 60 seconds and processed 1,080,747 inputs across parser, frame, invitation and spend workloads. [Fuzz result](evidence/wallet-065-fuzz.json)
- The 500-block Regtest storage workload ran at 20.85 blocks/s and reopened the database in 183.77 ms. The local wallet refresh measured 85.87 ms median and 285.26 ms p95 for the combined RPC, with 64 outputs, 50 history rows and 100 samples per mode. Builds and tests ran concurrently on this host. [Storage](evidence/wallet-065-storage-measure.json) [Wallet RPC](evidence/wallet-065-wallet-measure.json)
- Both Android ABIs rebuilt. Gradle passed unit tests, production lint, debug assembly, and unsigned bundle construction. The APK signature matches the prior test build. No authorized physical device appeared in the final Android build check. [Android](evidence/wallet-065-android-build.json) [Archives](evidence/wallet-065-android-artifacts.json)
- The Windows desktop and core advisory inventories contained zero matched vulnerabilities from OSV. [Desktop graph](evidence/wallet-065-desktop-dependencies.json) [Core graph](evidence/wallet-065-core-dependencies.json)
- The Windows executable has the GUI subsystem. Desktop installation verified 311 source files and all 745 release payload hashes. The isolated wallet opened in 4,355 ms and closed cleanly. The dist cleanup archived 34 Desktop entries and 61 workspace entries. [Delivery](evidence/wallet-065-desktop-delivery.json) [Cleanup](evidence/wallet-065-distribution-cleanup.json)
- The unchanged loopback churn test timed out during the first concurrent run. It passed on retry with 40 stalled sockets, 1,500 completed connections, an unchanged tip, clean shutdown and successful replay. It took 54.64 seconds. Sampled private memory reached 1,327,104 bytes and was 1,196,032 bytes after idle. [Churn](evidence/wallet-065-peer-churn.json)
- The two additional desktop clients passed 19 and 3 ordinary tests, respectively, and both passed strict Clippy. The primary desktop suite was rerun after reconciling the session network when auto-lock interrupts node creation.
- The Linux x86-64 CLI was built twice in independent source and target directories. The static ELF executable hashes matched. An offline Alpine VM verified the archive, transferred and restored 1 CRN on two Regtest nodes, replayed both chains, and checked ENOSPC. Existing wallet and database hashes survived the failed operations and recovery succeeded. [Linux runtime](evidence/wallet-065-linux-runtime.json) [Linux distribution](evidence/wallet-065-linux-distribution.json)
- The distribution folders keep the current Windows and Android wallet package and one Linux CLI archive plus its checksum. A final hardware check saw no authorized Android phone. [Device state](evidence/wallet-065-final-device-state.json)

## Wallet 0.6.7 unified saved-node list

The host used Windows x64 and Rust 1.100.0 with the GNU target. The isolated operator tests used the packaged CLI and loopback connections. The checks in this section cover the saved-node changes introduced in 0.6.6 and 0.6.7.

- `cargo test --locked --offline --release --target x86_64-pc-windows-gnu` passed all 26 core tests. They include saving stopped and running profiles, wallet recovery, phone pairing, corruption detection, six-process discovery, and fork recovery. The strict core Clippy command from the 0.6.5 section also passed on the changed core source.
- `cargo fmt --manifest-path wallet-ui/desktop/Cargo.toml -- --check` and `cargo clippy --manifest-path wallet-ui/desktop/Cargo.toml --locked --offline --release --target x86_64-pc-windows-gnu --all-targets --features visual-fixtures -- -D warnings` passed. `cargo test --manifest-path wallet-ui/desktop/Cargo.toml --locked --offline --release --target x86_64-pc-windows-gnu --features visual-fixtures` passed the seven default desktop tests.
- With `CAIRN_TEST_BIN` set to the packaged CLI, the same desktop test command with `operator::tests:: -- --ignored` passed both isolated operator tests. The first exercised pairing, mining, and clean shutdown. The second started three nodes across Mainnet and Regtest while keeping the wallet on Testnet, then selected a node on each of those chains. A failed selection preserved the existing wallet context. The separately invoked hardware test `mining::tests::gpu_matches_cpu_across_networks_and_nonce_boundaries` passed in 3.29 seconds. [Node selection evidence](evidence/wallet-067-node-selection-validation.json)
- Native fixtures showed the tab-free Network list at 420 and 1280 px and the offline network picker at 960 px. The production Windows GUI build used `cargo rustc --manifest-path wallet-ui/desktop/Cargo.toml --locked --offline --release --target x86_64-pc-windows-gnu -- -C codegen-units=8`. OSV returned zero matches for the 240 resolved Windows desktop packages. [Dependency inventory](evidence/wallet-067-desktop-dependencies.json)
- Packaging scanned 737 payloads with zero findings. Desktop delivery verified 329 tracked source files and all 737 payload hashes. Isolated startup reached the native window in 6,990 ms and closed cleanly before the shortcut was updated. The Android APK, unsigned AAB, and CLI were reused from the preceding verified build after checksum comparison. The phone was offline, so there was no physical installation. Windows held files open in Desktop's 0.6.5 package, so that copy was retained. [Desktop delivery](evidence/wallet-067-desktop-delivery.json) [Distribution](evidence/wallet-067-distribution.json)

## Wallet 0.6.8 engineering review

The primary Windows and Android candidate verified all 738 payload hashes. The packaged Windows app passed isolated startup and clean close. Android passed JVM checks, lint, native build and archive inspection. The compatibility suites passed after repairing node startup and pinning independently verified Android build dependencies. All 69 local automated cases passed. See [the engineering review](ENGINEERING_REVIEW.md) and [structured evidence](evidence/review-068-results.json) for revisions, commands, performance, package results, and the native platform checks still open. The candidate is staged independently of the installed 0.6.7 wallet.

## Wallet 0.6.9 saved node names

- cargo test --locked --offline --release --target x86_64-pc-windows-gnu passed 26 core tests. The primary desktop command with --manifest-path wallet-ui/desktop/Cargo.toml --features visual-fixtures -- --include-ignored --test-threads=1 passed 11 tests with the freshly built CLI. Formatting and strict Clippy passed for both manifests.
- The new regression verified a stopped node rename with an overlapping ID on another network, rejected a blank name, and reopened the saved label from disk. The operator test verified renaming selected running nodes in separate network contexts. [Rename evidence](evidence/wallet-069-node-rename.json)
- The initial Windows privacy scan found two local build-cache paths in the generated EGL and WGL bindings. The repaired build remapped the external Cargo cache to /cairn-build for both binding crates. The executable passed the privacy scan and the desktop suite passed again.
- The Desktop checkout matched the imported tracked source before the change. Packaging verified 739 payload hashes. The exact desktop executable opened an isolated workspace in 1983 ms and closed cleanly before the shortcut update. Android artifacts were reused after verifying their existing release hashes. [Delivery evidence](evidence/wallet-069-desktop-delivery.json)

## Wallet 0.7.0 continuous mining and five-minute networks

- Windows used Rust 1.100.0 on Windows 11 build 26200 with eight logical processors. Core command cargo test --locked --offline --release --target x86_64-pc-windows-gnu -- --test-threads=1 passed all 27 tests in the final run. The initial concurrent build and test wave logged loopback timeouts and a Testnet saved-session namespace mismatch. Saving and reopening the same authenticated namespace fixed Testnet reconnect. The next run exposed three wallet workspace fixtures pointing at the retired path. Updating the fixtures and the compatibility desktop defaults cleared the five-minute workspace tests.
- tools/verify-networks.ps1 mined on disposable profiles for all three networks. It verified genesis, 50 CRN of immature issuance, network separation, follower synchronization, and replay. In order Regtest, Testnet, Mainnet, the first mining CLI calls took 162, 143, and 606 ms. A five-minute ASERT schedule permits this on a fresh network. The three observed follower sync times were 867, 1604, and 93 ms. Both scripts used loopback and fresh data folders.
- tools/demo.ps1 -Nodes 5 -TransferRounds 3 restored a wallet, replayed all five profiles and reconciled the receiver at exactly 300000000 grains. The workload lasted 88.73 s. Sampled peak aggregate node working set was 42708992 bytes and aggregate database size was 716800 bytes. Locally polled transfers took 8.3 to 12.8 seconds and the three block convergence polls took 9.8 to 12.5 seconds with other validation work running on the host.
- cargo run --locked --offline --release --target x86_64-pc-windows-gnu --example fuzz -- 45 NEW-DIRECTORY completed 45000 ms of funded stateful mutation. It exercised 688755 block inputs, 689256 invitation inputs, 689135 transaction inputs, and 688758 wire inputs without a crash during the run.
- The Linux CLI packaging script built two byte-identical x86-64 musl binaries. The archive package passed privacy scanning and 298 payload hash checks. In the Alpine guest, an unprivileged user installed the exact executable, ran mining and transfers on two local nodes, restored a wallet, replayed both profiles, and verified recovery after an isolated 8 MiB disk-full test.
- Android assembleLiveDebug, testLiveDebugUnitTest, lintLiveRelease, and bundleLiveRelease passed with two JVM tests. The exact APK and unsigned AAB passed signature or unsigned-bundle checks, privacy scans, ARM64 and x86-64 native payload inspection, and 16 KiB alignment validation. The device reported installed version 0.5.0 with a signing certificate that differs from the 0.7.0 package. The in-place installation preflight stopped before the installed app changed.
- OSV advisory and licence jobs compared the locked Windows graphs and reported zero advisory matches across 97 core packages and 240 desktop packages. The ThreadSanitizer runner is tools/test-races.sh. Its platform check ran and reported that this Windows host cannot run the x86-64 Linux GNU sanitizer suite. Local concurrent tests exercise controlled scenarios and are not a substitute for the sanitizer.
- The requested legacy cleanup verified and removed the stopped two-minute Testnet chain database. The old Mainnet database is in use. Regtest, wallets, and backups were preserved. Build and test logs are under var/mining-070 in the Desktop checkout.

- The Rust mobile bridge passed two tests. The compatibility desktop suite passed 19 default tests and two separately run hardware and node-operator tests. The compatibility build warned that three mining telemetry methods are only used by the primary desktop client.
- The final Windows desktop command with --manifest-path wallet-ui/desktop/Cargo.toml --features visual-fixtures -- --include-ignored --test-threads=1 passed 11 cases, with strict Clippy and formatting checks for core and desktop. Three repeats of the loopback mining cancellation and restart regression passed. Four simultaneous observers read progress and requested stop. Every selected block survived restart. CPU and NVIDIA GeForce MX110 results agreed on the test vectors. In the 524288-hash nonce workload the CPU scan took 422975 microseconds and the GPU scan took 121107 microseconds.
- The first 0.7.0 APK passed package checks and installed after the owner removed the original app. The process still crashed during first launch on the physical Samsung, despite Android accepting the launch request. WalletPane now waits for its content view attachment before applying system-bar appearance. Android 0.7.1 passed the Gradle suite, native and bundle checks, a same-signer update, and two cold starts. The app remained in the foreground with the same process after eight seconds on each launch. [Physical device result](evidence/wallet-071-android-startup.json)
- The Windows build for source revision 1a03ee927bf5ecc3438c9be6702fe05e8960ad32 verified all 738 payloads and passed the per-user installer smoke test in a disposable target. The installed app opened its window in 2515 ms and closed cleanly. The Desktop shortcut was updated after verification. The ZIP was checked against the package manifest. [Windows delivery result](evidence/wallet-070-windows-delivery.json)

## Android 0.7.2 pairing and navigation

- cargo test --locked --offline --release --target x86_64-pc-windows-gnu --test phone -- --test-threads=1 passed seven cases. The Testnet case verified a read-only preview from a Mainnet workspace, strict wrong-network rejection on confirmation, and successful pairing on the invited chain. Cargo formatting and strict core Clippy passed.
- Both Android native ABIs rebuilt. The Gradle assembleLiveDebug, testLiveDebugUnitTest, lintLiveRelease and bundleLiveRelease tasks passed. The package checks verified the APK signing, 16 KiB alignment, both bundled ABIs, release bundle structure, and privacy checks.
- A physical Android API 35 phone launched the exact 0.7.2 APK twice and stayed in the foreground. The accessibility tree confirmed the five bottom tabs on startup and after tapping Network. Pair by QR and Paste invitation were present. The physical phone did not complete a Wi-Fi pairing. Its TCP attempts to the current gateway timed out before authentication. The scoped firewall rule was not installed because Windows elevation was canceled. Android 17 permission behavior was reviewed against the platform documentation and was outside the physical device test.
- [Evidence](evidence/android-pairing-072.json)

## Wallet pairing and navigation repair

- Core formatting, strict Clippy and all 27 Rust tests passed on Windows. The tests cover consensus, wallet recovery, failed pairing rollback, pinned TLS, replay protection, stale and revoked invitations, and six-node discovery and recovery. An initial regression assertion expected a closed-port refusal. This Windows host reported a timeout, so the rerun checks both valid socket outcomes and requires the previous connection to remain usable.
- The isolated three-chain verification started nodes on Mainnet, Testnet and Regtest, mined their first block, synced followers, rejected cross-network admin access, and independently replayed both stores. The Rust mobile bridge passed its two tests.
- Android 0.7.5 passed four JVM tests, strict release lint, and APK signature, ABI, 16 KiB alignment and bundle checks. It installed in place on a physical Android API 35 phone. The app opened with a locked wallet, allowed access to Network and Settings, and hid activity until unlock.
- Raw TCP on the phone failed before TLS over the home Wi-Fi, and reached the same existing listeners over the PC's mobile hotspot. The hotspot also reached an isolated Regtest listener. A separate USB-forwarding test reached a loopback-only Regtest listener and completed cleanup. These transport probes do not represent completed app pairing.
- A running Mainnet node reported a new accepted phone enrolment after the Android update. The device identifiers and pairing credentials were not collected into the report.
- The compatibility Android client's unit tests and release lint also passed. The review corrected a pre-existing Swift declaration inside the iOS appearance picker. The Windows host does not have Xcode, so the iOS source changes could not be built or run here.
- The first Windows packaging attempt stopped at the privacy scan. The wallet binary contained two machine-specific generated source paths from the EGL and WGL build outputs. Stripping the symbol table left both paths present. The documented Windows release build now remaps the build output directory as well as the source and dependency paths.
- Evidence files are under var/pairing-075.

The Windows desktop release test command was cargo test --manifest-path wallet-ui/desktop/Cargo.toml --release --locked --offline -- --include-ignored. All eleven tests passed with an existing compatible Windows node binary in CAIRN_TEST_BIN. The new regression starts isolated nodes on Mainnet and Regtest while Testnet remains selected and redeems each node-specific QR invitation. The icon test verified the Phosphor glyph at four display scales. CPU and GPU nonce-boundary vectors passed on the test host.

## Hotspot stability and wallet controls

The review ran on Windows 11 build 26200, with an Intel Core i5-8265U and approximately 20 GiB RAM. Rust 1.100.0 targeted x86-64 Windows GNU. Android builds used the pinned project Gradle wrappers, the Java and Android SDK tools recorded in the build logs, and ARM64 and x86-64 Rust libraries. Live node profiles and wallet files were outside the test scope. No router or firewall settings changed.

| Check | Observed result |
| --- | --- |
| cargo test --release --locked --offline --test phone phone_pairing_tolerates_delayed_tls_handshake -- --exact | The old client disconnected with Windows socket error 10060 when the TLS listener became available after 750 ms. The repaired client completed pairing within its existing eight-second deadline. The regression uses a real loopback gateway. |
| cargo test --release --locked --offline --test phone | Nine tests passed. Twelve two-client invitation races each admitted one client, and the resulting device sessions remained usable. The suite also checks network and pinned identity, expiry, replay, revocation, and failed pairing rollback. |
| cargo test --release --locked --offline | All 29 core tests passed. The suite covers six-process discovery and recovery, future timestamps, a shorter higher-work fork, malformed inputs, double spends, pruning, corrupt indexes, and replay from genesis. |
| cargo clippy --release --locked --offline --all-targets -- -D warnings | Core passed strict lint. Cargo formatting and git diff --check also passed. |
| cargo test --manifest-path wallet-ui/desktop/Cargo.toml --release --locked --offline -j 2 -- --include-ignored | All 11 primary desktop tests passed with a compatible prebuilt node in CAIRN_TEST_BIN. Tests cover stale snapshots, wallet and network switching, concurrent nodes, pairing, mining, shutdown, and CPU and GPU nonce verification. |
| cargo test --manifest-path mobile/rust/Cargo.toml --release --locked --offline | Both Rust mobile bridge tests passed. |
| Android gradlew assembleLiveDebug testLiveDebugUnitTest lintLiveRelease bundleLiveRelease | The primary build and strict release lint passed. Five JVM tests passed, including the transitions from connected to reconnecting and back, and the immediately visible authentication failure. Network refresh preserves the existing scroll offset so pairing and saved node controls remain in reach. APK signing, ARM64 and x86-64 payloads, 16 KiB alignment, and AAB validation passed. The compatibility Android client's testDebugUnitTest and lintRelease passed. |
| tools/verify-networks.ps1 | Isolated Mainnet, Testnet and Regtest nodes mined from genesis. Followers synchronized and replayed correctly. Each profile rejected cross-network administrative access. The final Windows node build passed the same three checks and synced the followers in 344–684 ms in the loopback sample. |
| tools/demo.ps1 -Exe CORE_BUILD -Nodes 5 -TransferRounds 3 | Five Regtest processes converged after all three transfers, the restored wallet recovered the expected 300,000,000 grains, and all stores replayed. The 45.86-second run sampled peak aggregate working set at 42.1 MB. Local relay polls took 5.69–6.24 seconds and block convergence polls 4.66–4.87 seconds. |
| Isolated loopback churn | Opened 40 stalled connections and completed 1,500 connection attempts with zero timeouts over 98.63 seconds. The tip stayed fixed and replay verified after clean shutdown. After idle, the process reported 1,224,704 private bytes, 105 handles and two threads. This measures the local peer listener on one compatible Windows build. |
| cargo run --release --locked --offline --example fuzz -- 60 DISPOSABLE_PROFILE | The 60-second campaign completed 356,085 block, 356,998 invitation, 356,319 transaction, and 355,928 wire inputs with no panic or crash. It also exercised funded stateful spends and frame parsing. |
| tools/test-races.sh | The platform check stopped with exit 2. This Windows host has no x86-64 Linux glibc runner available. The invitation races and network stress ran without sanitizer instrumentation. |
| Phone hotspot and iOS | The earlier release completed a phone pairing over the PC hotspot. ADB showed no authorized physical phone during the follow-up checks. Windows has no Xcode, so the iOS change received only a source review. |

### Security and release evidence

- The TLS repair preserves the certificate pin, network and method checks, and overall I/O deadline. It retries transient handshake reads on the same connection, before any wallet request is sent. No payment replay or weakening of authentication was added.
- OSV was queried for the locked dependency graphs on 2026-11-25. It found zero advised packages across core Windows (97), core Linux (96), primary desktop (240), Android Rust (111), and iOS Rust (95). Declared licences were checked for those graphs. The primary Android Maven scan checked 179 coordinates and found one build tooling advisory, with zero affected runtime coordinates. The compatibility Android Maven scan checked 191 coordinates with zero advisory matches.
- The primary build graph includes Kotlin Gradle Plugin 2.2.10. The affected code is KAPT's incremental annotation cache. The primary wallet has no KAPT tasks or sources and disables Gradle build caching. Its Kotlin compile step reported NO-SOURCE. The advisory remains in the build graph. The listed stable fixed Kotlin plugin versions do not document support for the project's current Gradle 9.9.2 and AGP 9.5.2 combination. [GitHub advisory](https://github.com/advisories/GHSA-r937-wjx7-w2jp) [JetBrains fix](https://github.com/JetBrains/kotlin/commit/bf51df665b458fda7c3eaf436c4d88dc119d7ec6) [Kotlin compatibility table](https://kotlinlang.org/docs/gradle-configure-project.html)
- The tracked source scan found no matched private wallet files, node databases, or credential patterns. The boundary review covered phone transport, invitations, Android stale responses and Rust-to-mobile entry points. The operating system and radio path need a separate physical retest using the updated client.
- Evidence lives under var/stability-076 in the Desktop checkout. Start with tls-regression-before.log, phone-tests.log, core-tests.log, desktop-tests.log, bridge-tests.log, android-verification-final-076.log, demo.log, peer-churn.json, verify-networks.json, fuzz.log, rust-audits.log and tsan-host.json. Release packaging writes release-delivery.json and dist/Cairn-Wallet-0.7.2 contains the manifest and SHA-256 sums.

## GPU isolation, wallet cache and controls

Windows 11 x86-64 on an Intel Core i5-8265U with Intel UHD Graphics 620 and NVIDIA GeForce MX110. Tests used disposable wallets and node profiles. No mining joined a public network.

- The Windows Application log recorded two access violations (c0000005) for the desktop wallet on 2026-11-25. Both faulting modules were igvk64.dll. The wallet now limits WGPU to Direct3D 12 on Windows, including instance creation. GPU discovery and scans run in a supervised process on all desktop platforms. The supervisor passes headers and a batch count through bounded pipes and independently verifies a returned nonce before it can submit a block.
- The offline cache is an authenticated, versioned and bounded file. An unlock derives the cache key from the authenticated seed and network. The cache contains balances, recent history and the saved time. Payment preparation and submission still use live validation. The first fixture incorrectly expected one matured reward at height four on Regtest. Two outputs can be spent in the next block. Its standalone initial failure is kept as cache-initial-failure.log.
- The source review checked the process watchdog, cancellation, pipe allocation bounds, proof of work validation, key lifetime, per-wallet and per-chain cache scoping, optional I/O failure, wallet transitions and locked dialog privacy. No dependencies were added. OSV returned zero advisories for 97 core Windows, 240 desktop Windows and 111 Android Rust registry dependencies. Declared licences were present for all queried dependencies.
- tools/test-peer-churn.ps1 ran 3,000 connections after opening 40 stalled connections on an isolated Regtest profile. It reported zero connection timeouts in 162.32 seconds. The node shut down cleanly and replay verified. After idle it reported 1,347,584 private bytes, 104 handles and two threads.
- tools/test-races.sh stopped at its platform check, exit 2. The Windows machine has no Linux GNU ThreadSanitizer runner. There is no Swift compiler or Xcode for the iOS changes.
- Raw logs and measurements for this work are in var/hardware-ui-review.

| Check | Observed result |
| --- | --- |
| cargo test --release --locked --offline --test wallet_workspace encrypted_snapshot_survives_offline_restart_and_rejects_corruption -- --exact | Passed. An unlocked offline wallet recovered its funded 100 CRN spendable balance and history. Wrong credentials, the other wallet and a corrupt cache yielded no snapshot. An offline payment could not be prepared. |
| cargo test --manifest-path wallet-ui/desktop/Cargo.toml --release --locked --offline --features visual-fixtures -- --include-ignored --test-threads=1 | The desktop regression build passed all 12 tests. The supervisor handled immediate exit, timeout and cancellation. CPU and NVIDIA results matched the reference nonce vectors. The final backend was checked separately on the production executable. |
| tools/test-gpu-worker.ps1 -WalletExe RELEASE_EXE | The regular Windows build ran on NVIDIA GeForce MX110 and Intel UHD Graphics 620 through Dx12. Both passed the startup vector and maximum nonce check and each scanned 524,288 bounded hashes. Elapsed time including startup and process messages was 2.90 s for NVIDIA and 9.20 s for Intel. |
| tools/demo.ps1 -Exe PRIOR_RELEASE_NODE -Nodes 8 -TransferRounds 10 | Eight isolated Regtest nodes reached height 14. Ten payments produced the expected 10 CRN balance and ten history entries. The wallet backup restored, and all eight databases replayed. The 1,132.98 s run sampled a peak aggregate working set of 69,320,704 bytes and 557,056 bytes of aggregate database growth. Relay polling took 34.61–60.11 s and convergence polling 39.30–64.78 s while compilation shared the same host. These observations include CLI polling and process startup. |
| cargo test --manifest-path mobile/rust/Cargo.toml --release --locked --offline | Both bridge tests passed. |
| cargo run --release --locked --offline --example fuzz -- 90 DISPOSABLE_PROFILE | Completed 938,315 block, 939,575 invitation, 939,696 transaction and 938,019 wire cases in 90 seconds. No panic or crash was reported. |

Android release lint first rejected the hard-coded unlock progress message. The resource fix is recorded in the next revision. The initial lint output is android-lint-initial.log.

- All 30 core tests passed on Windows with cargo test --release --locked --offline. The core and primary desktop passed formatting and strict Clippy. Both compatibility desktops passed cargo check --release --locked --offline after removing a GPU worker hook from the non-mining workspace client. The first compatibility client retained its pre-existing unused telemetry warning.
- tools/verify-networks.ps1 ran against the packaged Windows node. All three networks mined their first block, rejected cross-network administration, synchronized a follower and replayed both profiles. The isolated single-block follower sync samples were 365 ms on Regtest, 348 ms on Testnet, and 479 ms on Mainnet.
- Android assembleLiveDebug, testLiveDebugUnitTest, lintLiveRelease and bundleLiveRelease passed after the resource fix. Five JVM tests passed. The APK signature, both 64-bit ABIs, 16 KiB alignment, and release bundle passed verification. No authorized physical Android device was visible, so the package was not installed or exercised on a phone.
- The packages in dist/Cairn-Wallet-0.7.3 identify source revision c5bf356cbc39d203443bdea90addd332a94d2a0f. The privacy scan reported no matches. All 733 manifest hashes matched independently. The exact Windows wallet opened in an isolated profile, closed gracefully and became the verified shortcut target.

## Chain height label update

- Revision 8bb51d2 passed desktop formatting, release compilation, and an isolated launch and shutdown. Android passed five JVM tests, release lint, both 64-bit ABI checks, APK signing, 16 KiB alignment and bundle validation. The package privacy scan reported zero matches and all 733 hashes matched. ADB found no authorized phone. Raw results are in var/height-label-074.

## Android 0.8.4 saved nodes and connection feedback

Verified on Windows on 2026-11-27 from the Desktop working tree at base revision f8d26cb with local Android changes. The Android package reuses the core library from the verified 0.8.3 release. The connection test still uses the existing Rust workspace's authenticated status request.

| Check | Observed result |
| --- | --- |
| wallet-ui/android/gradlew.bat -p wallet-ui/android --offline --no-daemon --max-workers=1 assembleLiveDebug assemblePreviewDebug testLiveDebugUnitTest lintLiveRelease bundleLiveRelease | Passed. Five JVM tests passed. The initial build caught a screen enum reference resolving to an icon enum. The explicit screen qualifier fixed it. See gradle-initial.log and gradle.log under var/android-network-084. |
| cargo test --release --locked --offline --test phone | Ten passed in 65.87 s, including saved-node testing through an isolated authenticated gateway. See var/android-network-084/rust-phone.log. |
| tools/verify-android.ps1 -Ndk ANDROID_NDK -Directory dist/Cairn-Android-0.8.4 -BundleTool BUNDLETOOL_JAR -Evidence var/android-network-084/artifacts.json | Passed APK signature, ARM64 and x86-64 payload review, 16 KiB alignment, and bundle validation. Both SHA-256 entries matched on recheck. The APK signer matched 0.8.3. |
| git diff --check -- wallet-ui/android wallet-ui/README.md wallet-release.json | Passed. |
| Physical Android preview, synthetic Testnet nodes | The collapsed view was captured in var/android-network-084/network-collapsed-light.png. The completed pinned-error and scroll assertions, narrow dark capture, and live build installation are pending until the phone can reconnect. |

From the Desktop Cairn repository, resume the isolated physical UI check with:

    pwsh -NoProfile -File var/android-network-084/test-phone-fixture.ps1

The test uses synthetic saved nodes and checks their collapsed and expanded states. It also checks that a simulated failure is immediately visible above the tabs and preserves the position of the scrolled list. If it passes, resume with the authorized connected Android phone and the existing wallet installation:

    adb -s DEVICE_SERIAL install -r dist/Cairn-Android-0.8.4/Cairn-Wallet-rustdev.apk
    adb -s DEVICE_SERIAL shell dumpsys package org.cairn.wallet.rustdev
    adb -s DEVICE_SERIAL shell am start -W -n org.cairn.wallet.rustdev/org.cairn.wallet.WalletActivity
    adb -s DEVICE_SERIAL shell pidof org.cairn.wallet.rustdev

Confirm versionName 0.8.4, versionCode 38, a successful launch, and a running process after the launch settles. If Android rejects the signing identity, preserve the installed wallet app and data. The preview contains no real wallet or node data.

## Production hardening pass, 2026-11-27

The branch and exact commands are recorded in AUDIT_2026-11-27.md. The audited working tree passed 37 Windows core tests and isolated Mainnet, Testnet and Regtest replay. The five-node run completed 12 transfers, restored the encrypted wallet and replayed all profiles. Wallet reply regressions failed before the fix and passed after it.

The primary Windows wallet passed 14 standard and three operator and GPU tests. The compatibility desktop passed all 22 tests after repairing the harness's asynchronous readiness assumption. The Windows bridge passed its two tests. Android passed five JVM tests, strict lint, complete Maven advisory resolution, and local test package verification for ARM64 and x86-64 including native library digests and APK signing identity.

The original Linux archive passed hash checks, a loopback transfer and backup restore, and an isolated full-disk recovery test. The physical Android update is paused. Apple execution and ThreadSanitizer were unavailable on the host. See the audit record for current-source tool results, raw evidence and performance scope.

The audit also rebuilt the current Linux x86-64 CLI twice. Both executable hashes matched. The exact rebuilt archive passed offline installation, transfer, replay, backup restoration and disk-full recovery. The audited Windows CLI separately passed the backup recovery matrix for valid, wrong-password, wrong-network, truncated and corrupted inputs.

## Interruption recovery audit, 2026-11-27

The audit compared the Desktop Cairn working tree on wallet-interface-0.6.0 at base revision f8d26cb92aaf6d484ad5c121fe8b70520aaf53ac to the prior completed audit. All 106 audited source and build-input hashes matched. The Windows wallet and live node were running from the existing 0.8.3 package. Git reported 38 tracked edits and no staged changes before this documentation update. The Git object check and both diff checks passed. No interrupted Git operation, stale audit process, or partial Cairn write was found in the inspected repository and profile locations. Five workspace metadata indexes loaded with consistent references. No interruption-related repair was needed.

| Check | Observed result and evidence |
| --- | --- |
| `git diff --check`, `git diff --cached --check`, `git fsck --full --no-dangling` | Passed. See git-receipt.json and operation-receipt.json. |
| `cargo fmt --all --check`, `cargo clippy --release --locked --offline --all-targets -- -D warnings`, `cargo test --release --locked --offline`, `cargo build --release --locked --offline` | Passed on Windows GNU Rust 1.100.0. All 37 core tests passed, including abrupt process recovery, partition and replay, corruption rejection, interrupted broadcast, and pending fee policy. See core-*.log. |
| Windows desktop and Rust mobile bridge | 17 primary desktop, 22 compatibility desktop, three workspace desktop, and two bridge tests passed. Primary desktop formatting and strict lint passed. The bridge passed strict Clippy. See desktop-*, compatibility-desktop-tests.log, workspace-desktop-tests.log, and bridge-*.log. |
| Android `testLiveDebugUnitTest --rerun lintAnalyzeLiveRelease --rerun lintReportLiveRelease --rerun lintLiveRelease` | Five JVM tests passed. The analyzer and report tasks executed, and release lint passed. The offline dependency inventory resolved 177 Maven coordinates. See android-rerun.log and android-summary.json. |
| Release and dependency checks | All 732 shipped Windows entries, both audited Android files, the audited Linux archive, and the iOS 0.5.3 source archive matched their saved hashes. The Android signature, both ABIs, 16 KiB alignment, privacy scan, and bundle validation passed. Cargo dependency inventories and lockfile hashes matched the audited Linux core, Android bridge, and macOS desktop inventories. See checksums.json, android-package.json, ios-source-reconciliation.json, and dependency-reconciliation.json. |
| `tools/test-linux-vm.ps1` with the previous audited archive, `-KernelOptions noapic -TestDiskFull -TimeoutSeconds 420` | Offline Alpine x86-64 guest exited successfully. It checked all 298 package hashes, installed as UID 65534, completed a 1 CRN transfer, restored the backup, and replayed both nodes. A full 8 MiB test mount rejected writes and preserved the original database and wallet. See linux-runtime.log and the VM serial console. |
| `chain integrity` and `chain verify` on hash-checked offline copies | All 23 previous isolated audit databases replayed. Legacy Mainnet replayed 242 blocks and legacy Testnet replayed 1,051 blocks using the checked Windows 0.6.9 CLI. The current Testnet copy passed structural checks and replayed all 7,394 retained blocks. See audit-database-replays.json, legacy-replays.json, and the Testnet receipts. |
| Read-only Mainnet `node status` and `node block-fees --block TIP` | Local API responded at height 5,899 with 5,900 stored headers and bodies. The stored tip body and undo digest matched. The running node kept the file locked, so this is a selected-tip check. The active node and wallet were left untouched. See live-mainnet.json. |
| Synthetic wallet `create`, `backup`, and `restore` | Restore reproduced the address. Wrong credentials, wrong network, truncation, malformed records, and tampered ciphertext were rejected without creating a wallet. Original hashes matched. See wallet-backup-recovery.json and wallet-ciphertext-recovery.json. |

The first legacy verifier run reached structural success and then failed to open replay scratch under the restricted runner. Retrying on an isolated copy with normal local file access completed. Android's first artifact verifier run used an absolute report path where the tool expects a repository-relative one. Rerunning with a valid report path emitted the proof and matched the previous result. These retries required no source or production data changes.

Raw results are in the local Codex workspace under var/cairn-interruption-recovery. The prior physical Android walkthrough and installation remain paused. Apple runtime, Linux desktop, and GNU ThreadSanitizer were outside the available environment. The checks preserved the working edits, installed versions, and original wallets and node databases.

## Android 0.8.4 physical device validation, 2026-11-28

- Rebuilt the separate preview against the previously audited native libraries. On the physical Samsung, the fixture verified collapsed saved nodes, expansion, a simulated connection failure, scroll preservation during the test, and a message fixed near the bottom during subsequent scrolling. A narrow dark layout was captured. All fixture data was synthetic.
- The audited APK SHA-256 was cf2674cde8f82a2b557d50289678e0c33d733a28a8fcc7f28d2b645594de49eb. The package identity, signature, and 16 KiB alignment passed a fresh check.
- `adb install -r` upgraded the live wallet from 0.8.3 build 37 to 0.8.4 build 38. Android reported the same credential and device storage directory markers. The first launch check used an array comparison that incorrectly rejected the multiline response. The corrected check verified `Status: ok`, the resumed wallet activity, and the same running process after five seconds. No real wallet was unlocked.
- `installed.json`, `phone-fixture.json`, the screenshots, and build and launch logs are in the local Codex evidence directory `var/cairn-android-update-084`.

## Activity and Network update 0.8.5, 2026-11-28

Tested the working tree on base revision f8d26cb92aaf6d484ad5c121fe8b70520aaf53ac with its existing local edits. The targeted changes cover the primary Windows and Android wallets. All 26 audited shared core and bridge source and test hashes matched the prior audit.

| Check | Observed result |
| --- | --- |
| `cargo test --manifest-path wallet-ui/desktop/Cargo.toml --release --locked --offline --features visual-fixtures -- --include-ignored --test-threads=1` | 21 passed. The Activity tests cover appending without duplicating rows, retaining pending updates, invalidating stale tip and cursor state, and rendering at row 250 with 5,000 entries loaded. GPU and operator fixtures passed. |
| `cargo clippy --manifest-path wallet-ui/desktop/Cargo.toml --release --locked --offline --features visual-fixtures --all-targets -- -D warnings` and `cargo fmt --manifest-path wallet-ui/desktop/Cargo.toml --all --check` | Passed. |
| `cargo test --release --locked --offline` | 37 shared-core tests passed. The nine compiled suites also ran directly and passed in a second execution. |
| `wallet-ui/android/gradlew.bat --offline --no-daemon --no-build-cache --max-workers=1 testLiveDebugUnitTest lintLiveRelease assembleLiveDebug bundleLiveRelease assemblePreviewDebug` from the Android project | Seven JVM tests passed. Strict lint and the actual APK, bundle, and preview builds passed. Initial lint rejected an API 34 collection call for the API 29 minimum. Replacing that call and rerunning the suite resolved the failure. |
| `tools/verify-android.ps1` with the local NDK and bundletool | Signature, both ABIs, 16 KiB alignment, bundle validation, and package privacy checks passed. Build 39 uses the same signing certificate as the installed 0.8.4 APK. |
| Windows and combined package | The initial package scan rejected embedded build paths in the reused node executable. A fresh remapped CLI build passed privacy and Regtest genesis smoke checks. The final package passed privacy and all 737 manifest checks. The installed copy launched with a disposable profile, stayed open, and closed normally. The user's Start menu shortcut points to the verified 0.8.5 Windows executable. |

### Measured Windows rendering

Measured the Activity renderer in a headless 1024 × 720 viewport on Windows build 26200, Core i5-8265U, and 19.9 GiB RAM. Each run excluded 20 warm-up frames per dataset, then timed 100 frames. The table uses the median of three alternating before and after runs under shared workstation load. The measurement covers CPU layout and shape generation, excluding phone rendering, node I/O, and GPU presentation.

| Loaded transactions | Baseline p50 / p95 | Updated p50 / p95 | Shapes before / after |
| --- | --- | --- | --- |
| 50 | 2.741 / 5.023 ms | 0.456 / 0.742 ms | 225 / 109 |
| 100 | 5.869 / 7.919 ms | 0.419 / 0.668 ms | 375 / 109 |
| 1,000 | 7.656 / 10.644 ms | 0.656 / 0.723 ms | 375 / 109 |

The separate 5,000-row test alternated Overview and Activity and changed the scroll offset over 3,000 frames. It completed in 11.94 seconds with 48 process samples. After 1.5 seconds, private bytes stayed at 8,601,600, peak working set was 18,935,808 bytes, and handle counts stayed between 149 and 150. This is a short renderer stress result.

Reproduce the render test with `cargo test --release --locked --offline --manifest-path wallet-ui/desktop/Cargo.toml activity_render_measurement -- --ignored --nocapture`. Setting `CAIRN_ACTIVITY_STRESS=1` extends `activity_deep_scroll_renders_later_rows_with_bounded_paint_work` to the 3,000-frame workload.

The Android emulator lacked hardware acceleration. The original AVD referenced a retired SDK path, and a separate software AVD with the corrected path failed to complete boot within 165 seconds. With the phone unavailable, installation, visual interaction, frame-time, and on-device heap measurements remain pending for 0.8.5.

Raw benchmark samples, test logs, artifact metadata, and delivery receipts are in the local Codex evidence directory `var/cairn-activity-085`. The release files and checksums are in `dist/Cairn-Wallet-0.8.5`.

## Wallet setup before network switches, 2026-11-28

Cairn 0.8.6 on Windows and Android prompts before switching to a network that has no saved wallet. The desktop worker opens and provisions a candidate workspace before replacing the current one. Android checks the destination again immediately before adopting its workspace and saves the network preference after activation. When a destination node cannot be reached after setup, the saved wallet is available for a future attempt and the current selection stays in place.

| Check | Observed result |
| --- | --- |
| `cargo test --manifest-path wallet-ui/desktop/Cargo.toml --release --locked --offline --features visual-fixtures -- --include-ignored --test-threads=1` | 22 passed. Regressions cover the empty destination prompt, preserved unlocked session, invalid password, valid restore, return to an existing wallet, running-node selection, and a saved destination wallet with an unavailable node. |
| `cargo clippy --manifest-path wallet-ui/desktop/Cargo.toml --release --locked --offline --features visual-fixtures --all-targets -- -D warnings` and desktop formatting | Passed. |
| `cargo test --release --locked --offline` | 37 passed. All 26 previously audited shared core, test and bridge source hashes matched. |
| Android `testLiveDebugUnitTest lintLiveRelease assembleLiveDebug bundleLiveRelease` using the offline Gradle wrapper | Eight JVM tests passed. The network requirement regression distinguishes an empty destination, an existing destination wallet, and a same-network startup. Release lint and both package builds passed. |
| Android artifact and Windows installer verification | APK 0.8.6 build 40 matches the previous APK signing identity. Signature, native libraries, alignment and the unsigned bundle passed verification. The combined package passed its privacy and checksum checks. The Windows executable opened and exited normally with an isolated profile. |

The Windows renderer captured the modal in light mode at 1280 × 820 and dark mode at 820 × 760 using synthetic wallets and nodes. The physical Android walkthrough and installation remain pending because no authorized phone was connected. The local Codex evidence directory is `var/cairn-network-086`.


## Windows wallet setup recovery, 2026-11-29

The Windows working checkout was based on `f8d26cb92aaf6d484ad5c121fe8b70520aaf53ac` with existing local changes. The prior release lost the setup flow when the destination's selected wallet pointed to a file no longer at the registered path. A test with disposable Testnet and Mainnet workspaces reproduced `wallet-file-missing` before the fix. Windows 0.8.7 displays the destination wallet choices in that case, checks the chosen file before selecting it, and waits for a successful node connection before replacing the current workspace. Registered wallet paths, unlocked secrets, and the recovery file are not included in the prompt or test output.

| Command | Observed result |
| --- | --- |
| `cargo test --release --locked --offline --manifest-path wallet-ui/desktop/Cargo.toml missing_destination_wallet_opens_options_without_changing_the_current_session -- --nocapture` | Before the fix, reproduced the error in the node selection path. |
| `cargo test --manifest-path wallet-ui/desktop/Cargo.toml --release --locked --offline --features visual-fixtures -- --include-ignored --test-threads=1` | All 24 passed on the final source. Covered saving a stopped local profile despite a missing wallet file, creating nodes without wallets, node selection, an active unlocked Testnet session surviving setup, and unlocking a recovered Mainnet selection to its expected address. |
| `cargo fmt --all -- --check` and `cargo fmt --manifest-path wallet-ui/desktop/Cargo.toml --all -- --check` | Both passed. |

Choosing a local profile and launching a node use the same destination-wallet options after the node operation succeeds. Saving the node can proceed with a missing wallet file. The prompt can be dismissed without undoing the node operation, and provisioning a wallet from that prompt preserves the active network and node selection.

The core command `cargo test --release --locked --offline` passed all 37 tests with the changed shared wallet code. This included the wallet workspace persistence and encrypted backup cases, six-process discovery and recovery, and the shorter higher-work partition case.

Strict desktop Clippy passed with `cargo clippy --manifest-path wallet-ui/desktop/Cargo.toml --release --locked --offline --features visual-fixtures --all-targets -- -D warnings`. The Windows release build used Rust 1.100.0 x86-64 GNU with locked offline dependencies. The package contains 733 checksum entries. The independent privacy scan of the completed package counted 734 files including the checksum manifest and reported zero findings. The package reuses the checksum-verified node executable and Android 0.8.6 artifacts from the previous release.

The initial smoke probe picked up a startup window before the main wallet window appeared. The revised probe waited for the CAIRN Wallet window, confirmed it opened and exited cleanly with a separate disposable profile, and verified that the installed Start menu shortcut resolves to the exact packaged executable. The Windows wallet SHA-256 is `476c75c0f3c26814e760d6a3b30d8d0015373abe1f82c8667bfec1879bccefe2`.

The local evidence directory is `var/cairn-node-wallet-087` in the Codex execution workspace. `source-files.json` records the hashes of the changed sources and version files. `desktop-final-tests.log` and `core-tests.log` record the passing suites, and `installed.json` records the package launch and shortcut verification.

## Network connection actions and icons, 2026-12-02

This Windows and Android UI update builds on revision `f8d26cb` plus the existing Desktop working-tree changes. It groups local-node actions on desktop and applies connection-status symbols in the saved-node list. It uses the existing local-profile save command, connection validation, and QR payload. The icon code points come from [Phosphor Fill 2.1.2](https://raw.githubusercontent.com/phosphor-icons/web/v2.1.2/src/fill/style.css).

| Check | Observed result |
| --- | --- |
| `cargo fmt --check --manifest-path wallet-ui/desktop/Cargo.toml` | Passed |
| `cargo test --release --locked --offline --manifest-path wallet-ui/desktop/Cargo.toml --features visual-fixtures` | 28 passed and four opt-in checks skipped in this run |
| Same Cargo test command with `--bin cairn-wallet-desktop operator::tests::starts_ -- --ignored --test-threads=1` and `CAIRN_TEST_BIN` set to the release CLI | Two passed on isolated loopback. The remaining opt-in render benchmark and physical GPU check were outside this UI change. |
| `cargo clippy --release --locked --offline --manifest-path wallet-ui/desktop/Cargo.toml --features visual-fixtures --all-targets -- -D warnings` | Passed |
| `cargo build --release --locked --offline --manifest-path wallet-ui/desktop/Cargo.toml` | Windows x86-64 GNU release built with Rust 1.100.0 |
| `gradlew.bat --offline --no-daemon --max-workers=2 assembleLiveDebug assemblePreviewDebug bundleLiveRelease testLiveDebugUnitTest lintLiveRelease` | Build and lint passed. 11 JVM tests passed. |
| Android package inspection | APK signature, 16 KiB alignment, native libraries for arm64-v8a and x86_64, and AAB validation passed. The APK signer differed from the last recorded handset installation. |
| Windows exact-binary smoke and release checks | Wallet opened and exited on a disposable profile. The node retained its wallet port and certificate fingerprint across restart on Mainnet, Testnet, and Regtest. All 737 distributed files matched the manifest. |

Six actual Windows fixture screenshots with synthetic data show both themes, 455 px stacked controls, a centered local-node chooser, and online and offline endpoint cards. The screenshots are under `cairn-node-icons-screenshots` in the execution workspace. The Desktop release artifacts are under `dist/Cairn-Wallet-0.8.8-NodeIcons`. The iOS terminology changes were source-only on this Windows machine. No physical Android device was available for visual or installation verification.

The Android 36 x86-64 emulator was attempted with hardware acceleration disabled after the SDK reported no available hypervisor driver. The isolated process did not register a usable ADB device, so Android visual checks were unavailable. Build, unit test, lint, and package checks were completed.

## Wallet header and distribution, 2026-12-02

The binaries in `dist/Cairn-Wallet-0.8.8-Distribution` were built from the source recorded in the package's `SOURCE-REVISION`. The header now uses the same network and lightning symbols as the Network screen. Endpoint and fingerprint copy controls use a foreground color change and retain their accessibility labels and hit targets.

| Check | Observed result |
| --- | --- |
| `cargo fmt --check --manifest-path wallet-ui/desktop/Cargo.toml` | Passed |
| `cargo test --release --locked --offline --manifest-path wallet-ui/desktop/Cargo.toml --features visual-fixtures` | 28 passed and four opt-in tests skipped |
| `cargo clippy --release --locked --offline --manifest-path wallet-ui/desktop/Cargo.toml --features visual-fixtures --all-targets -- -D warnings` | Passed |
| `cargo build --release --locked --offline --manifest-path wallet-ui/desktop/Cargo.toml` | Windows release built with Rust 1.100.0 |
| Android live APK, preview APK, and unsigned release AAB | Built offline. 11 JVM tests passed and release lint passed. |
| Physical Android installation | The device received the verified APK and confirmed its checksum. The replacement installation launched and stayed running. |
| Windows release smoke | The packaged wallet opened and shut down on a disposable profile. Wallet ports and certificate fingerprints survived restart on all three disposable networks. |
| Package verification | 739 release files passed checksum verification. The Android APK and AAB were scanned after decompressing their 454 and 461 entries. The APK signature, 16 KiB alignment, and bundle validation passed. |
| Source and Git history review | Scanned 372 distributable files and 1,335 blobs reachable from the fetched GitHub branches and tags. No operator-specific paths, wallet files, private keys, or known-format credentials were detected. Email-like matches were image filenames, package coordinates, or synthetic identifiers. The existing non-relay commit address was a placeholder. |

The package contains a locally signed debug APK for Android and an unsigned release AAB. These checks covered the rebuilt Windows and Android clients. The nested archive and source scans checked for identifiable patterns and release files with sensitive extensions.

## Connection layout refinements, 2026-12-02

The source revision for `dist/Cairn-Wallet-0.8.8-Layout` is `9423ec265220f37e2a6252107d11bd2c4951e009`. The desktop and Android connection indicators share a center column. Android network filters use the existing 6 dp control gutter. The selected summary uses a lighter tint and its expanded actions use the regular surface. The desktop dialog requests 345 px of content width, down from 430 px. Its QR and close actions share a row.

- Desktop formatting and strict Clippy passed. The release suite reported 28 passed with four opt-in checks skipped. Visual fixtures at 455, 1040, and 1080 px confirmed header alignment, readable fingerprints, and room for the open QR in both themes. Captures are in `cairn-layout-screenshots` in the execution workspace.
- Android built the live APK, preview APK, and unsigned AAB offline. All 11 JVM tests and release lint passed. The verified APK installed in place on the connected phone under its existing signature. The installed checksum and app launch both passed. The physical-device check covered installation and startup.
- The Windows wallet passed its disposable-profile launch and shutdown checks. The packaged node retained its ports and certificate fingerprint across isolated restarts on each chain. The desktop and Start menu shortcuts point to the new package. All 739 package entries passed checksum verification.
- The publication tree and release package passed the scoped path and credential scans. All 454 APK entries and 461 AAB entries were checked after decompression.
