# Cairn validation

## M39 project verification and app improvements

- On Windows x64 build 26200, the baseline Rust suite passed 14 tests on an Intel Core i5-8265U with 4 cores, 8 threads and 19.9 GiB visible RAM. The test suite exercises canonical encoding and signatures, issuance and rollback against an independent outpoint model, TLS pairing and wallet recovery, corrupted and pruned storage, six-process discovery and recovery, and fork convergence by cumulative work.
- The Windows desktop inventory checked 240 locked Rust packages and the ARM64 Android inventory checked 111. Both found zero OSV matches. These are checks of the selected Rust graphs and the advisory database at the time of execution. [Windows desktop inventory](evidence/m39-desktop-dependencies.json) [Android Rust inventory](evidence/m39-android-rust-dependencies.json)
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
