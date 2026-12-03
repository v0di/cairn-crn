# Test commands and evidence

Run the suites in separate temporary node profiles. Build using the lockfiles and use synthetic Regtest data. The complete core command includes individual named library, model, transport, and wallet tests. Preserve the raw test logs and compare the exit code with the reported assertions.

```powershell
cargo fmt --check
cargo clippy --locked --offline --all-targets -- -D warnings
cargo test --release --locked --offline -- --test-threads=1
cargo test --locked --offline --test issuance --test consensus
cargo test --release --locked --offline --manifest-path wallet-ui/desktop/Cargo.toml --features visual-fixtures
cargo run --release --locked --offline --example fuzz -- 30 var/audit-fuzz-fixture
./tools/test-peer-stability.ps1 -Exe BINARY -Seconds 120
./tools/test-peer-churn.ps1 -Exe BINARY -Connections 1500
./tools/demo.ps1 -Exe BINARY -Nodes 5 -TransferRounds 24
```

The Android JVM checks and lint use `testLiveDebugUnitTest testPreviewDebugUnitTest lintLiveRelease`. The Windows-host ThreadSanitizer entry point refuses to start without x86-64 glibc Linux. Its existing `tools/test-races.sh` runs the core, bridge and desktop suites with ThreadSanitizer on the specified nightly toolchain and forces the unaffected Ed25519 backend.

## Observations and reruns

- The first release suite passed 57 tests, including the delayed body and shorter heavier-chain tests. The final core suite passed 59 tests. The Windows integration binaries also passed all eight system tests with `CAIRN_TEST_BIN` pointing to the exact final packaged node. The earlier debug delay run returned `rpc-connect` while compiling multiple targets in the restricted host context. Its cause was not established. The delayed body assertion passed in release mode and against the packaged node.
- The deterministic fee oracle passed in debug. The debug issuance and consensus runs passed all nine cases. The initial `Clippy` run identified a test-only module placement error and two legacy desktop lint findings. Those were corrected and the affected strict lint runs passed. The final core strict lint ran against all targets including the new oracle.
- The active Windows wallet's default suite passed 28 cases. A separate run explicitly enabled the four skipped cases and passed its hardware, node-operator and render checks. The mobile Rust bridge passed two cases and strict lint. Android ran 12 JVM tests each on Live and Preview and passed release lint. The arm64 and x86-64 native libraries, signed test APK and unsigned AAB passed package checks.
- The 30,001 ms seeded mutation campaign consumed 247,697 block, 247,722 transaction, 247,096 wire, 247,858 endpoint, and 247,179 connection-code inputs. It included stateful spend and framing checks and reported no crash during the run.
- The all-network smoke test covered Mainnet, Testnet and Regtest genesis, participation and isolated replay. The final five-node demonstration produced 24 observed transfers, restored the receiver and independently replayed each of the five chain databases.
- The final static Linux archive passed the offline VM install, two-node demonstration, replay, wallet backup and restore, and disk-full fault check. The exact Windows wallet launched in a disposable profile and closed normally. The Intel UHD 620 and NVIDIA MX110 worker checks passed again against that build.
- The final node reused the shared P2P and wallet listener and retained its certificate fingerprint across restart on all three networks. The same-format profile recovery fixture replayed five blocks, recovered the encrypted wallet address, found four history entries, and read the independently expected 100 CRN through the CLI.

[Named test output](evidence/test-results.txt) and [measurement records](evidence/measurements.json) were copied from the test outputs with local paths and transfer counter session IDs excluded.

The updated Android wallet installed in place on the Samsung SM-A057M, API 35, after it became available. The update retained application data. Two cold launches stayed in the foreground for five seconds each. The older separate Preview installation used a different signer and was left installed.

This Windows host has no WSL environment or Apple SDK. ThreadSanitizer on glibc Linux, macOS and iOS applications, and physical Internet-path measurements require separate runs.

## Hosted CI follow-up

The first private GitHub run passed Windows and macOS core, all three desktop jobs, Linux musl packaging, and the iOS simulator build. The Ubuntu core job reported `profile-in-use` in the parallel pruning fixture. Android stopped on Gradle verification for one JUnit module metadata file. The follow-up adds a lock-lifetime regression and pins that verified artifact. See the [first hosted run](https://github.com/v0di/cairn-crn/actions/runs/47035527858) for the original failure details.

The existing tests remain enabled in parallel. The pruning fixture now distinguishes real ownership contention from the wrong-network error. The iOS simulator build is hosted compilation evidence. iOS device use and sanitizer runs remain separate checks.

The second hosted run passed the previously failing Ubuntu core and legacy Android stages. The active Android lint stage then detected the newly released AGP 9.5.3 and Gradle 9.9.3 patches. The active build now pins those versions, verifies the Gradle distribution against its published checksum, and retains the same strict lint settings. [Second hosted run](https://github.com/v0di/cairn-crn/actions/runs/47065199885) · [Android Gradle release notes](https://developer.android.com/build/releases/agp-9-5-0-release-notes)
