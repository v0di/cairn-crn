# Cairn audit check matrix

The Windows host ran Rust 1.100.0. Chain, wallet and peer fixtures used disposable local profiles. The baseline is `3df7a353646c96d7091e2d4b95fd64f98ea5fa94` with the 36 pre-existing changes. Candidate code and lockfiles correspond to isolated revision `922951d2486b113e2e4f2d2d6c62af3a162e8dc1`. Android builds used the same source inputs. Linux executions ran inside an isolated x86-64 QEMU guest. File names below are relative to the separate audit evidence directory. The [audit report](ENGINEERING_AUDIT_AND_RELEASE_REPORT.md) records commands and fixture boundaries.

`PASS` means the required check has sufficient execution evidence for the stated scope. `BLOCKED` includes partial coverage, with the outstanding requirement stated in the row. No unchecked item counts toward release readiness.

| ID | Result | Source and observed evidence | Remaining scope |
| --- | --- | --- | --- |
| BASE-01 | PASS | `baseline-source.json`, Git worktree and local executable inventory | |
| BASE-02 | BLOCKED | Cargo manifests, CI, Android variants and iOS scheme inspected. `baseline-verify-networks.log` reproduced stale CLI invocation | Full script-by-script disposition |
| BASE-03 | BLOCKED | `baseline-core-isolated.log`, `baseline-desktop-reused-binaries.log`, `baseline-android.json` | Comparable native bridge baseline and complete performance baseline |
| BASE-04 | BLOCKED | Relevant source, protocol, storage, CI and distribution reviews | Complete per-file disposition |
| CORE-01 | PASS | `src/{ledger,transaction,crypto}.rs`, `tests/{conformance,parsers,kem}.rs`, `independent-genesis.json`, `candidate-core-patched.log` | |
| CORE-02 | PASS | Independent issuance arithmetic in `tests/conformance.rs`; one-grain overclaim, underclaim, maturity and archive replay passed in `candidate-issuance-replay.log` | |
| CORE-03 | PASS | `src/{pow,chain_index}.rs`, installed Argon2 C reference, `tests/vectors/asert.txt` and future-block regression | |
| CORE-04 | BLOCKED | `src/{ledger,node}.rs`, `candidate-core-patched.log` covers validation and conflicts | Dedicated exhaustive eviction and fee-priority evidence |
| CORE-05 | BLOCKED | `tests/chain.rs` shorter greater-work and deferred/equal-work forks passed; replay detects inconsistent indexes | Repeated cross-platform runs and independent UTXO model for deeper reorganizations |
| STORE-01 | BLOCKED | `src/store.rs`, `tests/chain.rs` writer lock, identity, index and reopen tests; five-node crash/reopen | Abrupt exits during sync and reorganization at controlled write boundaries |
| STORE-02 | BLOCKED | Missing-tail, activity-index and destination preservation passed; exact Linux Node passed tmpfs exhaustion and recovery in `candidate-linux-disk-full.log` | Read-only, truncated record and symlink variants on final artifacts |
| STORE-03 | PASS | `src/store.rs`, recovery regressions and `candidate-artifact-smoke.log`; Linux VM recovery in `candidate-linux.log` | |
| STORE-04 | BLOCKED | `tests/address_connections.rs` persistent pin and stale replacement checks; encrypted wallet round trip | Interrupted settings commits and competing writers across all clients |
| NET-01 | BLOCKED | Canonical addresses, loopback service admission and network separation in `candidate-core-patched.log` | Controlled IPv6 service matrix and every negotiated error on exact release builds |
| NET-02 | BLOCKED | `tests/{transport,kem}.rs`, hybrid group fixture and legacy pin checks passed | Independent TLS interoperability recheck for the final build |
| NET-03 | PASS | `tests/{address_connections,clients}.rs`, `src/{address_connection,transport}.rs`; first-use proof, rejected replacement, and saved pins tested | |
| NET-04 | BLOCKED | Patched five-node reorganization test, independent Mainnet and Testnet listeners and Regtest relay passed | Controlled packet loss and extended bootstrap-loss workload |
| NET-05 | BLOCKED | Parser/frame bounds and idle/busy handling passed | Extended slow-peer, queue saturation and churn resource study |
| NET-06 | BLOCKED | Socket partial I/O, concurrent counters, endpoint budgets and resets passed | Cross-client scope and delayed samples in actual UI sessions |
| WALLET-01 | BLOCKED | Encrypted round trip, wrong passwords, no overwrite and network separation passed | Full desktop and mobile recovery, rotation, auto-lock and deletion workflows |
| WALLET-02 | BLOCKED | `tests/{chain,clients}.rs` maturity, payment and replay; CLI checked exact 5,000,000,000 immature grains | Input-limit, reorg and pending/reserved comparisons across actual clients |
| WALLET-03 | BLOCKED | Shared review and payment submission regressions passed | Interruptions at native signing and broadcast boundaries |
| WALLET-04 | BLOCKED | Shared switch and stored pin tests, Android JVM baseline | Actual stale response and switching exercise across clients |
| WALLET-05 | BLOCKED | `tests/clients.rs` verifies default fail-closed and explicitly configured single-source operation | Conflicting filter and stale snapshot UI evidence across devices |
| WALLET-06 | BLOCKED | Local functional checks passed | Comparable acceptance-to-render latency under load |
| MINING-01 | BLOCKED | `src/pow.rs`, tests of worker accounting, bounds and cancellation; core mining and network submission passed | Full stale-template and competing-miner workload |
| MINING-02 | BLOCKED | Worker counting, previously built desktop baseline and CLI startup | Live control/resource measurements in exact Miner desktop build |
| MINING-03 | BLOCKED | One 48-block replay sample and two isolated five-node timings and resource profiles per build, headless Activity plus measured wallet scan and miner start | Long controlled workload, CPU, network and queue measurements |
| BRIDGE-01 | BLOCKED | Four patched Rust bridge tests passed, including lifetime and backup recovery | Per-boundary pointer and resource campaign |
| BRIDGE-02 | BLOCKED | JNI/FFI source and Android JVM suite | Device lifecycle and long native memory measurements |
| BRIDGE-03 | BLOCKED | ARM64 and x86-64 native binaries built and validated in Android packages | iOS target compilation and cross-platform fixture execution |
| DESKTOP_WALLET-01 | BLOCKED | 34 baseline desktop tests, startup and shared payments coverage | Exact Windows package end-to-end wallet UI workflows |
| DESKTOP_WALLET-02 | BLOCKED | Shared first-contact and saved-pin migration tests | Actual GUI entry, QR and rejected trust interactions |
| DESKTOP_WALLET-03 | BLOCKED | Exact Wallet launch, 34 desktop tests, light and dark layouts, optional render measurement and 3,000 headless scrolling/navigation frames | Full visual, keyboard, sizing and slow-operation evidence |
| DESKTOP_NODE-01 | BLOCKED | Baseline desktop lifecycle tests and patched core network tests | Final packaged profile create/reopen and recovery paths |
| DESKTOP_NODE-02 | BLOCKED | Shared operator and network tests | Actual multi-profile GUI operation under sync |
| DESKTOP_NODE-03 | BLOCKED | Exact Node desktop opened and closed; exact Windows and Linux Node CLI launched; light Network and narrow dark Setup captured | Keyboard and closing during an active node workload |
| DESKTOP_MINER-01 | BLOCKED | Shared trust tests and standalone Miner CLI help; five-node suite includes mining | Exact desktop first contact, changed pin and failure screens |
| DESKTOP_MINER-02 | BLOCKED | `src/pow.rs` cancellation and bounds passed | Actual desktop mining and quit during workload |
| DESKTOP_MINER-03 | BLOCKED | Exact Miner desktop opened and closed; narrow light Mining and dark Overview captured | Full visual and live mining load runs |
| ANDROID-01 | BLOCKED | 16 live and 16 preview JVM tests, lint, both ABIs, APK development signature, 16 KiB alignment and Bundletool passed | Complete manifest and permissions comparison of exact release package |
| ANDROID-02 | BLOCKED | Static checks only | Authorized handset or working emulator runtime |
| ANDROID-03 | BLOCKED | Unit tests cover part of app state | Runtime device lifecycle, layouts and load |
| ANDROID-04 | BLOCKED | Version 0.9.0 and build 42 align, dev APK and unsigned AAB staged | Production update signer and authorized upgrade fixture |
| IOS-01 | BLOCKED | Both XML plists parsed, source archived and privacy scanned | macOS/Xcode project lint and scheme build |
| IOS-02 | BLOCKED | Source present | iOS simulator or authorized device |
| IOS-03 | BLOCKED | Source archive rebuild is byte-identical | Signed bundle and exact device runtime |
| SECURITY-01 | BLOCKED | Three Rust lockfiles checked against OSV, 471 pinned package versions; Android OSV scan covered 177 Maven coordinates without matches. Patched `serde_json`; Linux D-Bus maintenance notices remain | Complete native and workflow advisory and licence review |
| SECURITY-02 | BLOCKED | Deterministic parser and canonicality suite passed | Compatible coverage-guided fuzzing and sanitizer campaigns |
| SECURITY-03 | BLOCKED | Core node, transport and traffic concurrency tests and two sampled process-family runs per build passed | Sustained resource snapshots and native shutdown races |
| SECURITY-04 | BLOCKED | Current source and scan fixtures, reachable Git blobs, Windows installer inputs, Android, iOS and extracted Linux payloads passed pattern scan | Hosted refs outside the fetched local references and all evidence types |
| SECURITY-05 | FAIL | Six synthetic privacy fixtures passed. Git metadata contains one non-placeholder author email in six commits reachable from the verified refs | Removing author metadata would rewrite the existing refs and needs separate authorization |
| SECURITY-06 | BLOCKED | Mapped-path native builds, matching clean Windows CLI executable hashes and matching iOS source ZIPs | All other native targets and cross-user builds |
| SECURITY-07 | BLOCKED | Core release signature/sequence tests and staged checksums | Platform distribution signatures and external trust-root artifacts |
| RELEASE-01 | BLOCKED | Version 0.9.0 build 42 aligned; two iOS source builds and two clean builds of each Windows standalone CLI reproduced | Windows GUI, Android and Linux binary reproducibility and archive ZIP wrapper comparison |
| RELEASE-02 | BLOCKED | Windows setup candidate compiled and hash verified; exact Windows GUI and CLI smoke; Linux CLI extraction and user-level installation passed in QEMU | Isolated Windows setup install, upgrade and uninstall |
| RELEASE-03 | BLOCKED | Linux CLI, Android APK/AAB and iOS source ZIP staged | Approved platform signing and mobile runtime |
| RELEASE-04 | BLOCKED | SHA-256 manifests, provenance and isolated payload scans; Linux and Windows Cargo inventories and notices | Complete platform licence/SBOM and signed release manifest |
| RELEASE-05 | BLOCKED | Private Git origin `main`, default HEAD and tagged release commit verified over Git | Hosted actions, metadata, and assets from an authorized GitHub session |
| RELEASE-06 | BLOCKED | Windows installer candidate and other assets staged separately | Publication authorization and distribution trust requirements |
| RELEASE-07 | BLOCKED | Corrected network verification command and Windows build instructions | Remaining historical script inventory, GitHub release copy and links |
| FINAL-01 | BLOCKED | All 51 final core tests with the original timeouts, 34 desktop tests and optional render fixture, four bridge tests, Rust fmt and strict Clippy, Android JVM and lint, Windows and Linux builds | Remaining platform/runtime and specialized concurrency evidence |
| FINAL-02 | BLOCKED | Clean Windows/Linux build, patched five-node integration, exact CLI genesis and recovery tests | Exact installer, full app flows and mobile runtime |
| FINAL-03 | BLOCKED | Checklist accounted for and known issues documented | Complete workload and assurance evidence |
| FINAL-04 | PASS | `STATUS.md`, audit report, artifact checksums, and explicit signing and publication status | |
