# Cairn validation

## 0.10.0 consensus cutover

The development build uses network IDs 50520001, 50520002 and 50520003. The new chains begin at empty genesis. The existing five-minute target, subsidy schedule and maturity remain intact. The 2 MiB block budget includes all headers and framing inside the block. The 256-input limit applies to both a transaction and the block aggregate. A transaction can use all 256 inputs and exclude other payments. Outputs remain limited to 128 including change.

The first Windows run failed four temporary-file tests with access denied. With TEMP and TMP pointing to a disposable writable directory the core suite passed. The initial full-input network fixture used a peer-only template method and was correctly denied. The corrected test uses public mining, checks the actual signed transaction and the reward including fees, reads the block through wallet sync and replays the reopened database.

On Windows, the core, desktop and mobile Rust packages passed strict Clippy. The first build passed 87 core tests and six mobile bridge tests. The revised network suite passed seven tests, including a 256-input payment and discovery after the preferred provider stopped. A 93-second reconnect exercise and a 48-block wallet scan passed. The latter reached height 48 after 7.389 seconds cold and 65 ms after restart. These measurements use disposable Regtest data. The Windows dependency inventories returned zero OSV matches. The isolated source archive scan returned zero findings.

The [five platform jobs](https://github.com/v0di/cairn-crn/actions/runs/53019274127) passed on fca375e, including Windows, Linux, macOS, Android build, lint and unit tests, and the iOS simulator build. The desktop suite passed 64 tests. Its separately run Activity benchmark measured a 0.582 ms p95 for 1,000 rows across 100 fixture renders. Mobile validation used builds and automated tests. Physical device behavior remains unverified.

The follow-up Windows regression `cargo test --release --locked --test chain near_two_mib_block_survives_filtering_and_replay` passed in 23.40 seconds. A 2,097,147-byte Regtest block with 133 inputs and 15,612 payment outputs survived encoding, compact filter checks, acceptance, reopening and chain verification. Adding one output exceeded the size limit and left the tip unchanged. The connection specification now gives the correct 2,097,153-byte frame maximum, including the operation byte.

A final local core run on Windows with `cargo test --release --locked --offline --all-targets --all-features` passed 90 tests, including all 15 chain tests and seven network tests. The two ignored measurements were exercised separately as described above. Core formatting and strict lint passed. The Send address fields now use leading alignment for each recipient on desktop and Android. Desktop visual fixtures covered a single recipient and a batch at 980 px in dark mode and a batch at 450 px in light mode. All address lines remained within the fields. The narrow layout scrolls to reach the payment action.

Reproduce with Rust 1.100.0 and writable temporary storage. Run `cargo test --release --locked --all-targets --all-features`, `cargo test --release --locked --test clients -- --ignored --nocapture`, then `cargo test --release --locked --manifest-path wallet-ui/desktop/Cargo.toml` and `cargo test --release --locked --manifest-path mobile/rust/Cargo.toml`. Run `cargo clippy --locked --all-targets --all-features -- -D warnings` for each manifest. Use `tools/reference-genesis.ps1` with the independent Argon2 executable on each profile to compare all five vector fields. The first platform run covered commit 3fb5006. The fallback rotation change followed that run.

## 0.9.0 validation

For the 0.9.1 wallet update, see the [live wallet validation record](docs/LIVE_WALLET_VALIDATION.md). The measurements below apply to their recorded 0.9.0 and earlier builds.

## Current engineering audit

See the [local audit follow-up](docs/LOCAL_AUDIT_FOLLOWUP.md) for the latest core, network, archive, client and packaging evidence. The [engineering audit and release report](docs/ENGINEERING_AUDIT_AND_RELEASE_REPORT.md) identifies the previous 0.9.0 artifacts and their tested revision. The [check matrix](docs/AUDIT_CHECK_MATRIX.md) records remaining validation requirements. Earlier evidence below applies to its recorded builds.

The [operator application validation](docs/OPERATOR_INSPECTORS_VALIDATION.md) records the current Node and Miner changes, Desktop distribution, verification evidence, and remaining scope.

The [independent services validation](docs/INDEPENDENT_SERVICES.md#observed-validation-on-december-5-2026) records new tests from the development tree based on `807c04b`. The release evidence below applies to the earlier integrated-client release.

December 4, 2026. Tested application source `aaa0478315890ef76957ddeca539634fafab6718`. Tests used Rust 1.100.0 on Windows x86-64 with an Intel Core i5-8265U, and a separate Alpine Linux x86-64 guest. All generated wallets, payments and chain state used disposable profiles. Mainnet and Testnet identity tests bound only to loopback.

See the [engineering review](docs/FINAL_ENGINEERING.md), [requirement map](TRACEABILITY.md), [economic schedule](ECONOMICS.md) and [ledger and network identifiers](PROTOCOL.md).

| Gate | Result | Evidence |
| --- | --- | --- |
| Ledger, storage, payment and cryptographic conformance | PASS | `RUST_TEST_THREADS=1 cargo test --offline --locked --release --all-targets --all-features` passed 32 tests. Coverage includes the three genesis vectors, exact issuance, higher-work fork selection, replay, KEM and signature vectors, wallet recovery, and signed release rollback checks. |
| Authenticated networking | PASS on loopback | The final network suite passed in 28.25 s. The Regtest fixture synchronized, mined, relayed a payment and reorganized. Separate Mainnet and Testnet listeners reported their own genesis. Three additional fixture runs took 67.837, 67.255 and 55.450 s. |
| Parser mutations | PASS | `cargo test --offline --locked --release --test parsers -- --nocapture` is the dedicated target. The full suite ran 24,576 deterministic content mutations, all seed truncations and three oversized cases. Six parsers were exercised in 0.034 s. |
| Rust bridge and native concurrency | PASS | `cargo test --offline --locked --release --manifest-path mobile/rust/Cargo.toml` passed 4 tests. The session close test exercises admission and resource release with an operation already holding the workspace mutex. |
| Strict lint and build | PASS | `cargo fmt --all --check` and `cargo clippy --offline --locked --all-targets --all-features -- -D warnings`, plus strict lint on the desktop and bridge manifests. The desktop Cargo package has no standalone unit-test functions. Its recorded evidence comes from the shared wallet tests and the installed runtime smoke check. |
| Windows x64 | PASS | `tools/smoke-cli.ps1` verified all genesis vectors, mined and reconciled 5,000,000,000 immature grains, then compared independent replay and recovery. `tools/install-wallet-windows.ps1` and `tools/smoke-desktop.ps1` rendered the locked wallet with a fresh isolated configuration and exited cleanly. The actual installed desktop binary rendered and exited in 1.94 s. |
| Linux x64 | PASS in offline Alpine VM | `tools/test-linux-vm.ps1 -TestDiskFull` checked the installed CLI as UID 65534, all genesis vectors, Regtest mining, replay, recoverable full storage and preservation of the original archive. |
| Android build and package | PASS | `tools/build-android.ps1 -Offline` passed 14 live and 14 preview JVM tests and strict lint. `tools/verify-android.ps1` verified the APK, both ABIs, 16 KiB alignment, Bundletool and archive-entry privacy. APK version is 0.9.0 build 42. |
| Android installation, pairing and physical runtime | NOT RUN | ADB reported two offline targets on the last check. The host emulator requires an unavailable acceleration driver. The existing phone installation was not changed. |
| iOS package | PASS for source | `tools/package-ios-source.ps1` prepared and scanned 45 source files. Xcode build, simulator runtime and Apple signing were not run on this Windows host. |
| Known dependency advisories | PASS for packaged targets | OSV found zero advisories in 130 core, 113 Linux CLI, 243 Windows desktop and 125 Android Rust packages per ABI. The Gradle graph check found zero across 177 Maven coordinates. The cross-platform desktop graph has three informational maintenance notices for D-Bus crates outside the shipped Windows graph. |
| Clean build comparison | PASS for CLI binaries | Independent clean exports produced byte-identical Windows and Linux CLI binaries using the pinned toolchains and remapped paths. GUI and Android build reproducibility was not measured. |
| Distribution signatures | NOT RUN | The APK has development signing. The AAB and iOS package require platform distribution signing. The release policy tests used disposable verifier roots. No production root or key was provisioned for this package. |
| Large workloads, coverage-guided fuzzing and race instrumentation | NOT RUN | No 10/50/100/1,000-peer run, WAN impairment campaign, 24/72-hour soak, sanitizer, Miri, Loom or coverage-guided fuzz campaign was completed. Short repetitions and deterministic regressions cover a narrower workload. |
| GitHub | PASS for branch synchronization | The source revision was observed on `release-cutover` after a fast-forward push. Private Actions results and repository release assets were unavailable through the browser session. No public release or network was started. |

The three all-platform desktop advisories report discontinued standalone crates, which have successors in zbus 6. They apply to a Linux GUI dependency graph outside this package. [RUSTSEC-2026-0370](https://rustsec.org/advisories/RUSTSEC-2026-0370.html) · [RUSTSEC-2026-0371](https://rustsec.org/advisories/RUSTSEC-2026-0371.html) · [RUSTSEC-2026-0372](https://rustsec.org/advisories/RUSTSEC-2026-0372.html)

## Performance and limits

- The 64-block Regtest workload (`cargo run --offline --locked --release --example replay -- NEW.redb 64`) wrote 544,768 bytes. Under concurrent build and test load, reopen was 0.465 s and independent replay was 69.079 s. Proof-inclusive acceptance measured 1.155 s at p50, 1.500 s at p95 and 2.103 s at p99. The run mined and committed its blocks in 189.257 s. Its execution conditions differ from earlier release measurements.
- A repeat of that 64-block workload after the build jobs finished used the same 544,768 bytes. Reopen was 0.151 s, replay was 15.928 s and mining plus commit took 39.210 s. Acceptance latency was 200.606 ms at p50, 585.681 ms at p95 and 1,128.406 ms at p99. The two current runs measure the effect of different host loads.
- `tools/repeat-network.ps1 -NetworkTest NETWORK_TEST_EXECUTABLE -Repeats 3` sampled every 200 ms. Peak aggregate working set was 534.89–535.12 MiB across seven processes including the harness. Peak private memory was 477.17–477.69 MiB, with 1,002–1,005 handles and 94–96 threads. This workload lasted about 190.5 seconds across three runs. It does not establish long-run resource stability.
- `cargo run --offline --locked --release --features bench-profile --example profile` sampled 36 Argon2d configurations nine times each. For 64 MiB, two passes and one lane, the median local proof attempt was 194.368 ms. This is about 5.14 attempts per second for that measured workload. Wallet refresh response correctness was verified, but cross-device balance latency and battery usage were not measured.
- The Mainnet initial target accepts approximately one of 2,048 uniformly distributed proof tags. In an idealized unstructured search model, oracle call count scales with the square root of the expected classical trials. An oracle call would need a reversible proof circuit. Coherent memory, time-memory tradeoffs and error correction are outside the measured CPU benchmark. The model does not yield an estimate for practical quantum hardware.

## Artifact hashes

| Payload | SHA-256 |
| --- | --- |
| Windows x64 CLI | `325178facda83d98ce54023c5ae44ad55679a4a1adbcae42bbd6e3ee9a0e1eef` |
| Windows x64 desktop | `00eddc598e970b6940137ed3033097d21fafcd723cae6e2eed3472ade6e09b42` |
| Linux x64 static CLI | `1daa54d06d5e723c0a37524d0a482e0d5fc90efb28aad944736c27017a0000c8` |
| Android development APK | `eac1b926a35c1ced3d82b13c81a922676bb3f6e34f75b02eb311ae8e508cdc19` |
| Android unsigned AAB | `2ca8be589662b87f3ee01b45bf9d83fa978923e160c95cee73381495cca79542` |
| iOS source ZIP | `2f3122f274566f47d5fb8893ad2424df82eb543e19d3eed190359b8f4b56b95f` |

Build and install using [BUILD.md](BUILD.md). Verify the exact payloads against the distributed `SHA256SUMS`. The validation gate remains open for physical Android, hosted cross-platform CI, production signing and the unexecuted stress and instrumented suites.

## Original client restoration at 0591afc

The Windows and Android clients use the original presentation from Cairn revision `e70c5768`. The current protocol remains in use. [The restoration record](docs/ORIGINAL_CLIENT_RESTORATION.md) documents source provenance, desktop comparisons, packaging checks, the debug network failure and the successful optimized network rerun.
