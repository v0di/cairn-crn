# Rust cutover plan

## Exact issuance candidate

1. Establish the preceding baseline, independently reproduce its issuance and publish the economic comparison before consensus changes.
2. Specify new commitments and exact grain rounding, then implement shared consensus and audit all consumers of network identity and the monetary limit.
3. Run `cargo test --release --locked`, all client suites, the isolation test `tools/test-37m-reset.ps1`, the five-node demo and storage, mining and failure tests on disposable profiles.
4. Verify release binaries, dependency and privacy scans, document unchecked platforms and preserve an old-chain rollback path. Publish the evidence with the candidate.

## Wallet connection and network header verification

1. Verify wallet endpoint terminology and confirm that both CLI names return the same details.
2. Run the core, desktop operator and Android suites against disposable profiles. Measure directional TCP payload counters and check that switching endpoints resets rate sampling.
3. Check prior and current node compatibility on loopback. Inspect representative Windows light, dark and compact fixtures.
4. Smoke-test the release binaries and verify package checksums before updating the Desktop source. Record device and platform limitations in [Validation](VALIDATION_REPORT.md).

1. Share the protocol codec and transaction validation between an offline replay verifier and disk-backed chain.
2. Add durable archival and pruned state, recovery, import/export and reindex tooling.
3. Add bounded multi-peer TCP sync, authenticated administrative API, mempool, standalone mining and backup-compatible local wallets.
4. Replace desktop and mobile UI paths and verify their operation across platforms.
5. Run deterministic and adversarial tests, local process tests, fault tests, corpus fuzzing, benchmarks, dependency review and release checks. Promote the completed tree and retire the superseded JavaScript sources and packages.

## M26

1. Add a disk-backed history index and reorganisation tests. Keep historical evidence from M25 and validate migrations into new profiles.
2. Exercise shared mobile wallet flows over a real TLS loopback service. Test trust binding, replay, expiry, revocation, key isolation and backup interoperability.
3. Build the Android APK/AAB and the iOS source archive and simulator app where the host supports them. Run camera and wallet flows, audit the selected dependencies, scan and checksum artifacts. Keep the operator's working legacy deployment available until the replacement is verified.

## M27

1. Package a Linux x86-64 CLI archive. Require deterministic builds, a static ELF check, a verified dependency inventory, file hashes and licence notices.
2. Run the integration suite and demonstrate the archived executable on Linux. Configure the workflow to exercise the same artifact as users receive.
3. Record the remaining platform, device and public Testnet work in [RELEASE_CHECKLIST.md](RELEASE_CHECKLIST.md).

## M28 Windows wallet refresh

1. Bring the visual design and QR flows from the original Cairn wallet into the native Rust desktop app. Check compact layouts, balance privacy, mining, and theme controls.
2. From the project root, run `cargo fmt --check --manifest-path desktop/Cargo.toml`, `cargo clippy --manifest-path desktop/Cargo.toml --all-targets --locked --offline -- -D warnings`, and `cargo test --release --locked --offline --manifest-path desktop/Cargo.toml`.
3. Run the release against a disposable Regtest profile. Assemble and scan the Windows package with `tools/assemble-desktop.ps1` and verify the Desktop copy with `tools/install-local.ps1`.

## M29 Desktop path selection

1. Add native open, save, and folder pickers to the desktop app. Cover wallet selection, new-wallet destination, backup, restoration, and node data.
2. Repeat the M28 formatting, lint, and release checks. Verify selected paths with an encrypted backup and restoration test, and exercise the pickers in Windows.
3. Refresh the Windows dependency inventory using `tools/inventory.ps1 -Manifest desktop/Cargo.toml -Target x86_64-pc-windows-gnu -Audit`, then rebuild and verify the Desktop delivery.

## M30 Desktop action feedback

1. Clarify existing-wallet and new-wallet actions. Display notifications across pages for completed actions, connection status, and errors.
2. Test the notice outcomes, responsive layout, and authenticated Regtest connection. Rebuild with the unchanged Windows dependency inventory and verify the release checksums.
3. Verify automatic expiry independently for success, informational, and error notifications. Package the build with auto-expiry for Windows.

## M33 Desktop wallet setup

1. Require authenticated wallet unlock before exposing wallet data. Add an encrypted-wallet creation dialog with network selection, and persist shortcuts per network.
2. Place unobtrusive fade-out notifications at the bottom. Verify compact layout and confirm that notifications do not move page content.
3. Run the encrypted wallet, persisted shortcut, creation-network, node, and expiry tests. Build and verify the Windows package.

## M34 Wallet chooser

1. Make the top-bar wallet control open the current network's saved list, with actions to browse, create, and restore.
2. Exercise the control and action routing with pointer events at regular and compact desktop widths. Run the release suite with local Regtest endpoints and verify the Windows package.

## M35 Distribution consolidation

1. Use a bounded wallet-view query and background refresh. Verify the result against known pending and confirmed payments and benchmark the old request sequence against the combined response.
2. Recheck core, desktop, mobile, consensus boundaries, three isolated networks, reproducible binary builds, artifact privacy, licences and dependency advisories. Compare protocol 1 economics against a lower-cap alternative.
3. Export the newest qualified artifacts and source as one `cairn` folder. Update the existing private GitHub history using only reviewed source and sanitized validation evidence. Retire confirmed obsolete copies after protecting wallet and node data.
4. Run `tools/demo.ps1 -Nodes 5 -TransferRounds 24` against the packaged CLI. Run `tools/test-linux-vm.ps1 -TestExecutables MANIFEST -TestDiskFull` to verify the release archive, isolated filesystem exhaustion, and replay as an unprivileged Linux user.
5. Run `cargo run --release --locked --example fuzz -- 60 NEW-DIRECTORY` for the signed-spend and framed-wire campaign. Keep the default parser campaign available without a profile directory.

## M36 Android desktop design

1. Bring the desktop palette, font, and wallet cards to a compact Android layout. Verify contrast and exact amount display. Keep pairing, signing, backup, and wallet storage on the existing Rust pathways.
2. Run `testDebugUnitTest`, `lintRelease`, the Android package builds, and `tools/verify-android.ps1`. Check package identity and the debug signer against 0.3.3 before transferring 0.3.4 to the phone.

## M37 Phone access from the desktop

1. Enable the existing authenticated wallet listener for every desktop node launch. Select a local IPv4 address, try port 39491 first, and test the fallback when a second listener occupies that port.
2. Run the desktop suite and strict Clippy. Set `CAIRN_TEST_BIN` to the packaged CLI and run the ignored `desktop_launch_enables_pairing_even_when_the_preferred_port_is_busy` case. Verify an authenticated phone session and confirm its token cannot shut down the node.

## M38 Android pairing storage

1. Use Android-compatible atomic writes for encrypted wallets and pairing credentials. Test successful reconnect, storage failure, and refusal to replace an existing wallet through create or restore.
2. Run the Rust phone tests and strict lint. Build Android 0.3.5 with `tools/build-android.ps1 -Ndk PATH -Offline`, then run `tools/verify-android.ps1 -Ndk PATH -BundleTool JAR`.
3. Verify the Android upgrade signer, deliver the update in place, and check a fresh QR pairing over Wi-Fi.

## M39 End-to-end verification and app improvements

1. Rerun the core and wallet suites, three-network checks, peer and recovery scenarios, seeded parser and protocol checks, and isolated resource workloads. Record timings, memory, coverage boundaries and any repaired failures.
2. Verify masked-by-default password controls on desktop, Android and iOS. Exercise wallet creation, restoration and payment review while keeping passwords local.
3. Add a desktop mining device selector. Compare the GPU's bounded nonce search against the CPU on the same inputs, validate GPU results on the CPU before submission, and test cancellation and unavailable adapters.
4. Rebuild and verify distributable artifacts. Update the source review and readiness record with the exact scope established by the checks.

## Desktop wallet and fragmented balances

1. Exercise a wallet with more than 128 mature output records over local RPC. Compare a true shortfall, a payment above the single-transaction limit and a successful payment that uses a later page after reservations.
2. Render Activity and Send in light and dark mode at narrow and desktop widths. Check hidden balances and the funding guidance.
3. Run the desktop suite, loopback pairing and mining checks, and strict lint. Verify the current Windows package against its checksum manifest before copying it to the Desktop project.

## Wallet interface and mountain brand

- Regenerate the native brand assets with tools/render-brand.ps1.
- Run desktop layout, wallet and localhost tests with cargo test --locked --release --manifest-path desktop/Cargo.toml.
- Exercise the shared phone wallet state with cargo test --locked --release --test phone. Build, lint and package the native Android app through tools/build-android.ps1. Exercise lock, unlock, backup and restore on an isolated Android installation.
- Build iOS with Xcode and the pinned Rust toolchain using mobile/README.md. Record archive and runtime validation separately.
# Wallet workspace candidate

## Desktop remote wallet and connection QR

1. Reuse wallet TLS and node selection beneath both clients. Keep local process operations behind explicit local profile checks. Commit endpoint and trust together.
2. Add desktop remote entries and the optional connection QR. Decode in the shared Rust layer. A scan fills the mobile form and requires separate confirmation.
3. Verify from empty profiles with signed payments, trust changes, corrupt or failed writes, stale concurrent sessions, and real node restart. Run the core, operator and mobile suites, parser campaign, and available app captures before packaging.

1. Validate old wallet envelope discovery, backup recovery, node interoperability, and authorization. Run `cargo test --locked --release --test wallet_workspace --test phone`.
2. Validate desktop formatting, strict lint, amount presentation, layout and PNG input. Run `cargo fmt --manifest-path clients/desktop/Cargo.toml --check` and `cargo test --locked --release --manifest-path clients/desktop/Cargo.toml`.
3. Build Android and iOS using [the candidate commands](clients/README.md). Test Android with isolated app storage. Run the iOS simulator build on macOS.
4. Package and verify the artifacts. Use the platform results in the validation report to decide when to activate the new entry points.

## Wallet 0.6.5 node and mining checks

1. Format and run strict Clippy for the core and the primary desktop client. Run both release test suites and explicitly run the isolated desktop operator test with the freshly built CLI.
2. Run tools/verify-networks.ps1 against the release CLI. Verify two peers per chain, cross-network rejection, clean shutdown, supply, and chain replay. Run the five-node payment demo and peer-churn test.
3. Run the parser and validation campaign, storage and wallet measurements, Android native builds, tests, lint, and artifact checks. Verify that the test APK matches the previous signing certificate before attempting installation.
4. Render the desktop Network, create-node, Mining, and lock views. Install the verified release and retain one supported package per platform in dist.

## Wallet 0.6.7 saved-node checks

1. Use `cargo test --locked --offline --release --target x86_64-pc-windows-gnu` to verify the existing ledger, storage, phone protocol, and workspace behavior.
2. With `CAIRN_TEST_BIN` pointing to the release CLI, run the desktop `operator::tests::` checks explicitly with `--ignored`. Verify concurrent launch across chains, selection, failed selection, and graceful shutdown.
3. Check narrow and wide versions of the unified Network list and the Settings picker. Verify package hashes and isolated Windows startup before updating the shortcut.
