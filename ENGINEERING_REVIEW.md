# Cairn engineering review

The review started on 2026-11-23 from `470072d6ad1ec7922749bd6294d258468fd49093`. The Git checkout was clean. The working source matched the tracked source, with differences in 11 historical evidence files kept in place. The Windows shortcut points to Wallet 0.6.7 from `b7e24b6f028725e2f2a5cc7bf81c2d7d69693ed5`. The package contains the Windows CLI, Android 0.6.5 APK and unsigned AAB, and 737 verified payload entries. The Linux x86-64 CLI ships separately.

The default clients are `wallet-ui/desktop` and `wallet-ui/android`. The `desktop`, `clients`, and `mobile` trees remain in scope where they build or have a release entry point. The native bridge in `mobile/rust` serves Android and iOS. The current wallet interface has no iOS package. CI configuration and actual device or operating-system execution have separate evidence.

## Review checklist

| Area | Main boundaries | Verification |
| --- | --- | --- |
| Consensus and blockchain | `src/codec.rs`, `consensus.rs`, `ledger.rs`, `node.rs`, `store.rs`; `PROTOCOL.md` and `ECONOMICS.md` | Consensus vectors, independent UTXO model, monetary conservation, cumulative-work fork test, and three-network genesis isolation and replay |
| Storage and recovery | `src/store.rs`, `rpc.rs`, `wallet.rs`, `commands.rs`; `STORAGE.md` | Integrity and pruning tests, process restart, disposable disk-full guest, encrypted restore, and migration from a previous binary |
| Peer discovery and node lifecycle | `src/node.rs`, `wire.rs`, `phone.rs`, `wallet_client.rs`, desktop operator | Core discovery and partition tests, loopback churn, multi-node demo, independent node starts and selection, invitation expiry and revocation |
| Wallet and payments | `src/wallet.rs`, `phone_wallet.rs`, `wallet_client.rs`; desktop and Android request handling | Exact amount, authorization, restart and intent tests, spend limit and cross-context behavior |
| Desktop and mobile | `wallet-ui`, `clients`, `desktop`, `mobile` | Native Windows package and fixture renders, Android Gradle tests and package inspection, device state and macOS/iOS tooling availability |
| Mining and performance | `src/consensus.rs`, `desktop-shared`, `examples`, `tools/demo.ps1` | CPU/GPU parity, mining and shutdown tests, storage and RPC timings, sustained loopback and process resource sampling |
| Security boundaries and release | `mobile/rust`, local credential files, all lockfiles, CI, and packaging tools | Source review, dated OSV inventories, platform and licence checks, artifact and secret inspection, exact binaries and checksum verification |

## Baseline and environment

- Scratch logs, synthetic profiles, and test outputs are under `var/review-068`. Publish only the scrubbed summaries under `evidence`.
- The Windows baseline passed 26 Rust core and 10 default or explicitly selected desktop checks. Core and primary desktop formatting and strict Clippy passed. Three local-only primary/follower pairs each mined the expected first block and independently replayed it. The results include network identity and foreign network rejection.
- The Linux desktop locks `zbus_names`, `zvariant`, and `zvariant_derive` through AccessKit's AT-SPI accessibility stack. RustSec lists them as unmaintained following consolidation into `zbus` 6. These entries describe maintenance status. [Names](https://rustsec.org/advisories/RUSTSEC-2026-0371.html) [Wire format](https://rustsec.org/advisories/RUSTSEC-2026-0370.html) [Derives](https://rustsec.org/advisories/RUSTSEC-2026-0372.html)
- The baseline Android Gradle run passed. Both candidate native ABIs rebuilt. The first candidate Gradle run could not connect to its JVM test worker within 120 seconds. A one-worker retry passed both JVM tests, strict lint, debug assembly, and bundle creation. The ADB check listed no ready device, and the emulator hypervisor check reported a missing driver. The software emulator attempt with the existing AVD was refused because another instance holds it.
- The separate Linux release archive passed payment, restore, independent replay, and the 8 MiB disk-full test in an offline Alpine VM. This result applies to the existing Linux release archive.
- The repaired Windows core suite passed all 26 tests. The packaged CLI also passed the same-format upgrade rehearsal and the isolated three-network checks. This candidate preserves the frozen consensus and existing wallet and database formats.
- GitHub returned a runner-start failure for every platform job in [the private CI run](https://github.com/v0di/cairn-crn/actions/runs/45283228780). Every job had zero executed steps. The platform annotation identifies account billing or the spending limit. iOS and macOS native validation remain outstanding locally.

## Confirmed findings and changes

| Finding | Scope and impact | Repair and evidence |
| --- | --- | --- |
| A rejected password consumed payment approval | Shared phone-wallet and workspace authorization. A correct retry returned `payment-review-expired` even though the user had reviewed the amount and fee. | A failed password no longer consumes the existing review. Successful signing consumes it before persistence or network submission. The phone regression now checks wrong password, a correct retry against the same review, and rejection of a duplicate authorization. The updated test reproduced the failure on the original core. |
| Android retained parts of the old draft after a node change | The app reset the review and balance but kept the recipient and amount and left old callbacks in the same context. | Node changes reset all private view state and advance the context. Android compilation and lint passed. The Rust selection tests separately verify context handling. |
| Android could report a backup saved before its stream closed | Some document providers report write errors on `close` or revoke access to a destination. The app could queue success followed by an error. | Report success only after the stream closes successfully. Request truncating output, handle refused access, and scope the callback. Native Android build and lint cover this path. A provider-level device test requires an authorized Android runtime. |
| Release metadata only checked legacy clients | The release script could pass despite disagreement between the primary wallet's sources. The coordinated check described an earlier wallet generation. | Track and verify the primary desktop version and Android version/build separately. Keep the legacy installation and iOS source package bound to their own metadata. |
| The loopback churn harness treated any admission delay as an immediate node failure | The first run stopped at a one-second connection timeout. Once inbound slots are occupied, a queued connection may time out while the node stays responsive. The script was present locally and absent in the Git checkout. | Use bounded, measured connection attempts, require 1,500 completed connections, validate authenticated status and replay, and record handles and threads. The rerun against the existing binary completed 1,500 connections and closed cleanly. |
| The compatibility desktop launcher missed readiness when the preferred phone port was occupied | Its integration test received the starting notice instead of a confirmed node status. The launcher discarded the child's readiness signal and polled for three seconds. | Skip a known occupied preferred port, retain process-exit fallback, and validate the bounded ready message before reporting an authenticated connection. All 21 compatibility desktop cases passed on the repaired source. |
| Outdated legacy Android build dependencies | OSV matched 49 build-classpath advisories across Guava, Netty, Commons Compress, jose4j, Bouncy Castle, and JDOM. The baseline runtime graph returned zero matches. | Update the affected transitive build components within the existing AGP and Gradle pair. Match the 41 newly selected Maven Central artifacts against official HTTPS data before recording SHA-256 values. Strict dependency verification stayed enabled. The repaired resolved graph returned zero advisory matches across 191 coordinates. |

## Commands and interpretation

Run from the project root with the pinned Rust 1.100.0 toolchain and Windows GNU prerequisites in [BUILD.md](BUILD.md). The original CLI was `dist/Cairn-Wallet-0.6.7/Windows/cairn-rust.exe`. The repaired CLI was built with `cargo build --locked --offline --release --target x86_64-pc-windows-gnu` and staged under `var/review-068`.

```powershell
$target = 'x86_64-pc-windows-gnu'
$desktop = 'wallet-ui/desktop/Cargo.toml'
$env:CAIRN_TEST_BIN = (Resolve-Path 'var/review-068/cairn-rust.exe').Path
cargo fmt --check
cargo clippy --locked --offline --release --target $target --all-targets -- -D warnings
cargo test --locked --offline --release --target $target
cargo fmt --manifest-path $desktop -- --check
cargo clippy --manifest-path $desktop --locked --offline --release --target $target --all-targets --features visual-fixtures -- -D warnings
cargo test --manifest-path $desktop --locked --offline --release --target $target --features visual-fixtures
cargo test --manifest-path $desktop --locked --offline --release --target $target --features visual-fixtures -- --ignored --test-threads=1
./tools/test-profile-migration.ps1 -Before 'dist/Cairn-Wallet-0.6.7/Windows/cairn-rust.exe' -After $env:CAIRN_TEST_BIN -SameDiskFormat
./tools/verify-networks.ps1 -Exe $env:CAIRN_TEST_BIN
./tools/demo.ps1 -Exe $env:CAIRN_TEST_BIN -Nodes 5 -TransferRounds 24
./tools/test-peer-churn.ps1 -Exe 'dist/Cairn-Wallet-0.6.7/Windows/cairn-rust.exe' -Connections 1500
./tools/check-wallet-release.ps1
```

Before the fix, the focused command `cargo test --locked --offline --release --target x86_64-pc-windows-gnu --test phone workspace_pairs_and_authorizes_an_exact_payment_through_the_existing_gateway -- --exact` reproduced the payment error. The same regression passed in the repaired core suite. Core replay includes a 48-block independent outpoint model, a shorter higher-work fork, a six-process recovery run, and disk and owner-index corruption checks. All ten primary desktop cases passed when including the separate operator and GPU run. Both versions completed the five-node workload and recovered 2,400,000,000 grains with 24 history entries. The upgrade rehearsal opened and replayed a same-format profile directly and also exported and imported it into a new profile. The restored wallet had exactly 10,000,000,000 spendable grains and four historical coinbase entries.

The metadata check also rejected a distinct build number in a disposable copy. Six native synthetic fixture captures covered both themes, 420 and 1280 pixel widths, and lock, Overview, Network, Mining, and payment review. The Computer Use window lookup timed out after retry and reinitialization. The fixture pictures and operator tests therefore provide separate evidence from hands-on keyboard and screen-reader validation.

The compatibility desktop suite passed all 21 cases with `cargo test --manifest-path desktop/Cargo.toml --locked --offline --release --target x86_64-pc-windows-gnu -- --include-ignored --test-threads=1`. The workspace desktop suite passed all three cases using `clients/desktop/Cargo.toml`, and the native bridge passed both cases using `mobile/rust/Cargo.toml`, with `--locked --offline --release --target x86_64-pc-windows-gnu` on each. Formatting and strict Clippy passed for all three packages. The compatibility launcher fix is a follow-up source change. The 0.6.8 candidate package contains the primary desktop and Android clients.

### Local network performance

| Windows workload | Baseline | Repaired CLI |
| --- | ---: | ---: |
| Five nodes and 24 payments | 548.81 s | 549.63 s |
| Median / p95 transaction relay polling | 6.86 / 12.62 s | 6.34 / 11.45 s |
| Median / p95 block convergence polling | 7.25 / 14.29 s | 6.47 / 14.65 s |
| Peak combined sampled working set | 43,683,840 bytes | 43,929,600 bytes |
| Peak combined sampled private memory | 9,510,912 bytes | 9,773,056 bytes |
| Combined database growth | 696,320 bytes | 696,320 bytes |

Relay and convergence observations include CLI startup, polling, and concurrent compilation on the same eight-logical-CPU host. The workload checked that each peer observed one mempool entry and every node returned to zero after the block. The baseline churn rerun opened 40 stalled sockets and completed 1,500 additional connections in 61.6 seconds. Sampled private memory reached 1,323,008 bytes and was 1,216,512 bytes after idle. Handles declined from a sampled peak of 112 to 104 and threads from six to two. The repaired CLI opened 40 stalled sockets and completed 1,500 additional connections in 82.83 seconds with zero timeouts. Sampled private memory peaked at 1,249,280 bytes and returned to 1,191,936 bytes. Handles stayed at 104 and threads declined from four to two. Both runs finished with the same tip, graceful shutdown, and successful replay. These are bounded observations for the tested workload.

### Storage and wallet RPC measurements

Windows x64 build 26200, Intel Core i5-8265U, eight logical processors, Rust 1.100.0 GNU. The release example `measure NEW-DIRECTORY 500` constructed, mined, validated, and durably committed 500 empty Regtest blocks at 9.30 blocks/s. It reopened the 1,118,208-byte database in 191.85 ms and compared its integrity digest afterward. This duration includes filesystem flushes and competing work on the host.

The `measure_wallet NEW-DIRECTORY` release example tested 64 outputs and 50 history rows with 100 samples per mode. A combined balance and history request took 10.81 ms median and 11.21 ms p95. The three-request path took 31.60 ms median and 32.25 ms p95. Both paths checked the same tip and exact spendable value. These measurements concern local RPC on this host.

The 60-second `fuzz 60` parser campaign processed 3,293,925 block, 3,297,036 invitation, 3,292,678 transaction, and 3,291,533 wire samples. The 60-second funded-state campaign `fuzz 60 NEW-DIRECTORY` additionally exercised spend validation and framed reads. It processed 3,448,244 samples. Both campaigns exited cleanly with 16,623,416 samples combined.

### Dependency and platform limits

The 2026-11-23 OSV queries matched no advisories in the checked Windows or macOS primary Rust wallet graphs, the Windows or Linux core graphs, or the Android and iOS ARM64 bridge graphs. Linux desktop's three maintenance advisories are tracked above. The primary Android Maven graph matched the Kotlin Gradle plugin advisory in the build scope. The Java wallet keeps Gradle build caching disabled. The runtime graph had zero matches in this scan. [OSV API](https://google.github.io/osv.dev/api/) [Kotlin advisory](https://github.com/advisories/GHSA-r937-wjx7-w2jp)

The fresh Android AVD software boot also did not reach an Android ready state within 162 seconds. Its process was closed. Phone pairing, backup-provider failure, and camera interaction still need on-device verification. The Windows host supplied no Xcode, and the hosted macOS jobs never started.

The compatibility Android rescan used `tools/audit-android.ps1 -Offline -Evidence var/review-068/osv-legacy-android-patched.json`. It checked 205 scope entries and 191 distinct package versions. Maven Central publishes checksums alongside artifacts. The review compared SHA-256 sidecars where provided and downloaded the upstream artifact over HTTPS to calculate SHA-256 when the sidecar was unavailable. Strict verification then checked all resolved bytes. [Maven Central checksum requirements](https://central.sonatype.org/publish/requirements/#provide-file-checksums)

The repaired compatibility Android build passed all five JVM cases with `gradlew.bat -p mobile/android --offline --no-daemon --no-build-cache --max-workers=1 :app:testDebugUnitTest :app:lintRelease :app:assembleDebug :app:assembleDebugAndroidTest :app:bundleRelease`. The instrumented test APK built for a future device run. The separate compatibility source revision is `57bc83e1f0a7a9ec055129decfc6b383c53594e5`. Across all local automated suites, 69 cases passed after their applicable changes.

### Candidate build and exact artifact checks

The candidate build source is `cc6fbb0e2471d2f8fffde8d89e9219f17b06e1a6`. The distribution directory is `dist/Cairn-Wallet-0.6.8-rc`. `tools/package-wallet-ui.ps1` scanned 738 payloads and the manifest verified all 738 hashes. The SHA-256 of `SHA256SUMS` is `d3e5fb6fb77f4710cd4c7aa46b9c946855daaa62832318ca4a31411e3e862c21`. The exact production Windows binary showed its native window in 472 ms with an empty isolated profile and closed cleanly. The installed 0.6.7 shortcut and live profiles are separate from the candidate.

Windows used `cargo rustc --manifest-path wallet-ui/desktop/Cargo.toml --locked --offline --release --target x86_64-pc-windows-gnu -- -C codegen-units=8`. The preview built with `--features visual-fixtures -- -C opt-level=1`. Android used `tools/build-android.ps1 -Ndk var/android-ndk-r30 -Offline -NativeOnly -Destination var/review-068/android-jni` followed by `gradlew.bat -p wallet-ui/android --offline --no-daemon --no-build-cache --max-workers=1 --stacktrace assemblePreviewDebug assembleLiveDebug testLiveDebugUnitTest lintLiveRelease bundleLiveRelease`. The candidate test APK has build number 24 and uses the same verified project test certificate as the prior Android APK. Both native ABIs in the APK and unsigned AAB match the rebuilt outputs byte for byte. The 16 KiB alignment, APK signature, and unsigned AAB structure passed archive validation. Phone installation remains unverified.

The Linux CLI archive test used `tools/test-linux-vm.ps1 -Qemu QEMU -QemuPrefix @('-L', FIRMWARE) -Kernel KERNEL -Initramfs INITRAMFS -KernelOptions noapic -TestDiskFull -TimeoutSeconds 300`. The exact prior archive has SHA-256 `63daf749949d5f7812170f67340fe2da4f16b71b2d85d32525dcf9a0de77cd81`. The guest ran with no host networking, using a private 8 MiB tmpfs for the disk-full test. The Linux desktop remained untested at runtime. Windows and Android reproducibility across independent clean hosts remains unverified for this candidate. Public network operation was outside this review.

The regular results and artifact links are collected in [review-068-results.json](evidence/review-068-results.json). Verification compared 62 runtime source files with the packaged source revision and found zero differences. The scoped source scan matched zero machine paths or secret signatures in the 337-file candidate snapshot. Cleanup found zero remaining review-owned compatibility node processes.
