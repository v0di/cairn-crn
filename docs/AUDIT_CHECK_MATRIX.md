# Cairn audit check matrix

The Windows host ran Rust 1.100.0. Chain, wallet and peer fixtures used disposable local profiles. The baseline is `3df7a353646c96d7091e2d4b95fd64f98ea5fa94` with the 36 pre-existing changes. The earlier candidate corresponds to isolated revision `922951d2486b113e2e4f2d2d6c62af3a162e8dc1`. Current shared source is recorded at `e172e895f9c451243f3a8cf259ee91d13343df5b`. Linux executions ran inside an isolated x86-64 QEMU guest. File names below are relative to the separate audit evidence directory. The [follow-up report](LOCAL_AUDIT_FOLLOWUP.md) records commands and fixture boundaries.

`PASS` means the required check has sufficient evidence. `PARTIAL` records a result with unfinished or unverified scope. `BLOCKED` identifies a specific missing platform, credential, access or authorization. `FAIL` records an observed condition that still fails the requirement. The remaining-scope column identifies work that is still open.

| ID | Result | Source and observed evidence | Remaining scope |
| --- | --- | --- | --- |
| BASE-01 | PASS | `baseline-source.json`, Git worktree and local executable inventory | |
| BASE-02 | PARTIAL | Cargo manifests, CI, Android variants and iOS scheme inspected. `baseline-verify-networks.log` reproduced stale CLI invocation | Full script-by-script disposition |
| BASE-03 | PARTIAL | `baseline-core-isolated.log`, `baseline-desktop-reused-binaries.log`, `baseline-android.json` | Comparable native bridge baseline and complete performance baseline |
| BASE-04 | PARTIAL | `local-per-file-review-final.csv` records hashes and screening for all 410 audited repository paths and flags sensitive boundaries by line. `local-powershell-syntax.json` records all 40 scripts | Exhaustive manual semantic review of every path |
| CORE-01 | PASS | `src/{ledger,transaction,crypto}.rs`, `tests/{conformance,parsers,kem}.rs`, `independent-genesis.json`, `candidate-core-patched.log` | |
| CORE-02 | PASS | Independent issuance arithmetic in `tests/conformance.rs`; one-grain overclaim, underclaim, maturity and archive replay passed in `candidate-issuance-replay.log` | |
| CORE-03 | PASS | `src/{pow,chain_index}.rs`, installed Argon2 C reference, `tests/vectors/asert.txt` and future-block regression | |
| CORE-04 | PARTIAL | `src/{ledger,node}.rs`, `candidate-core-patched.log` covers validation and conflicts | Dedicated exhaustive eviction and fee-priority evidence |
| CORE-05 | PARTIAL | `tests/chain.rs` shorter greater-work and deferred/equal-work forks passed; replay detects inconsistent indexes | Repeated cross-platform runs and independent UTXO model for deeper reorganizations |
| STORE-01 | PARTIAL | `tests/chain.rs` interrupted uncommitted Redb edits and killed an open writer after a committed block. Recovered tips, balances and source bytes matched. Five-node crash/reopen passed in the same suite | Exact storage-engine commit interruption and termination during active reorganization |
| STORE-02 | PASS | Missing-tail and activity-index checks passed. The packaged Linux Node and the rebuilt umbrella CLI passed tmpfs exhaustion, read-only path, 16-byte and 4,096-byte truncation, and symlink destination cases | |
| STORE-03 | PASS | `src/store.rs`, recovery regressions and `candidate-artifact-smoke.log`; Linux VM recovery in `candidate-linux.log` | |
| STORE-04 | PARTIAL | `tests/address_connections.rs` covers stale pin replacement, competing trust writers and preservation of the committed pin when a staged file is abandoned; encrypted wallet round trip passed | Interrupted settings commits and competing writers across all clients |
| NET-01 | PARTIAL | Canonical addresses, loopback service admission and network separation in `candidate-core-patched.log` | Controlled IPv6 service matrix and every negotiated error on exact release builds |
| NET-02 | PARTIAL | `tests/{transport,kem}.rs`, hybrid group fixture and legacy pin checks passed | Independent TLS interoperability recheck for the final build |
| NET-03 | PASS | `tests/{address_connections,clients}.rs`, `src/{address_connection,transport}.rs`; first-use proof, rejected replacement, and saved pins tested | |
| NET-04 | PARTIAL | The final core passed all network tests and the additional five-node reorganization, crash recovery and seed-loss workload passed eight consecutive runs in `local-network-stress-retest.ndjson` | Controlled packet loss and multi-hour bootstrap-loss workload |
| NET-05 | PARTIAL | Parser/frame bounds and idle/busy handling passed | Extended slow-peer, queue saturation and churn resource study |
| NET-06 | PARTIAL | Socket partial I/O, concurrent counters, endpoint budgets and resets passed | Cross-client scope and delayed samples in actual UI sessions |
| WALLET-01 | PARTIAL | Encrypted round trip, wrong passwords, no overwrite and network separation passed | Full desktop and mobile recovery, rotation, auto-lock and deletion workflows |
| WALLET-02 | PARTIAL | `tests/{chain,clients}.rs` maturity, payment and replay; CLI checked exact 5,000,000,000 immature grains | Input-limit, reorg and pending/reserved comparisons across actual clients |
| WALLET-03 | PARTIAL | Shared review and payment submission regressions passed | Interruptions at native signing and broadcast boundaries |
| WALLET-04 | PARTIAL | Shared switch and stored pin tests, Android JVM baseline | Actual stale response and switching exercise across clients |
| WALLET-05 | PARTIAL | `tests/clients.rs` verifies default fail-closed and explicitly configured single-source operation | Conflicting filter and stale snapshot UI evidence across devices |
| WALLET-06 | PARTIAL | Local functional checks passed | Comparable acceptance-to-render latency under load |
| MINING-01 | PARTIAL | `src/pow.rs`, tests of worker accounting, bounds and cancellation; core mining and network submission passed | Full stale-template and competing-miner workload |
| MINING-02 | PARTIAL | Worker counting, previously built desktop baseline and CLI startup | Live control/resource measurements in exact Miner desktop build |
| MINING-03 | PARTIAL | One 48-block replay sample per build, eight follow-up five-node runs over 468 seconds, headless Activity plus measured wallet scan and miner start | Long-lived processes, CPU, network and queue measurements |
| BRIDGE-01 | PARTIAL | Five patched Rust bridge tests passed, including null and oversized FFI buffers, lifetime checks and backup recovery | Extended native resource campaign and instrumented allocator coverage |
| BRIDGE-02 | PARTIAL | JNI/FFI source and Android JVM suite | Device lifecycle and long native memory measurements |
| BRIDGE-03 | PARTIAL | ARM64 and x86-64 native binaries built and validated in Android packages | iOS target compilation and cross-platform fixture execution |
| DESKTOP_WALLET-01 | PARTIAL | 34 baseline desktop tests, startup and shared payments coverage | Exact Windows package end-to-end wallet UI workflows |
| DESKTOP_WALLET-02 | PARTIAL | Shared first-contact and saved-pin migration tests | Actual GUI entry, QR and rejected trust interactions |
| DESKTOP_WALLET-03 | PARTIAL | Earlier exact Wallet launch, light and dark layouts and 3,000 headless frames. Current 34 desktop tests and optional Activity measurement passed | Full visual, keyboard, sizing and slow-operation evidence on rebuilt artifacts |
| DESKTOP_NODE-01 | PARTIAL | Baseline desktop lifecycle tests and patched core network tests | Final packaged profile create/reopen and recovery paths |
| DESKTOP_NODE-02 | PARTIAL | Shared operator and network tests | Actual multi-profile GUI operation under sync |
| DESKTOP_NODE-03 | PARTIAL | Exact Node desktop opened and closed; exact Windows and Linux Node CLI launched; light Network and narrow dark Setup captured | Keyboard and closing during an active node workload |
| DESKTOP_MINER-01 | PARTIAL | Shared trust tests and standalone Miner CLI help; five-node suite includes mining | Exact desktop first contact, changed pin and failure screens |
| DESKTOP_MINER-02 | PARTIAL | `src/pow.rs` cancellation and bounds passed | Actual desktop mining and quit during workload |
| DESKTOP_MINER-03 | PARTIAL | Exact Miner desktop opened and closed; narrow light Mining and dark Overview captured | Full visual and live mining load runs |
| ANDROID-01 | PASS | 16 live and 16 preview JVM tests, lint, both ABIs, candidate APK development signature, 16 KiB alignment and Bundletool passed on the rebuilt app. The exact staged APK and AAB matched the reviewed manifest and passed privacy checks | |
| ANDROID-02 | PARTIAL | Checksum-verified development APK installed and launched on a physical phone, as recorded in `local-followup-phone-replacement.json` | Full QR, network and wallet workflows on device |
| ANDROID-03 | PARTIAL | JVM tests and physical startup passed. The isolated software emulator did not complete boot within its probe window | Device lifecycle, responsive layouts and load |
| ANDROID-04 | BLOCKED | Version 0.9.0 and build 42 align. The existing signer mismatch was detected and a fresh, authorized install succeeded | Production update signer and same-signer upgrade with data preservation |
| IOS-01 | BLOCKED | Both XML plists parsed, source archived and privacy scanned | macOS/Xcode project lint and scheme build |
| IOS-02 | BLOCKED | Source present | iOS simulator or authorized device |
| IOS-03 | BLOCKED | Source archive rebuild is byte-identical | Signed bundle and exact device runtime |
| SECURITY-01 | PARTIAL | Three Rust lockfiles checked against OSV, 471 pinned package versions; Android OSV scan covered 177 Maven coordinates without matches. Patched `serde_json`; Linux D-Bus maintenance notices remain | Complete native and workflow advisory and licence review |
| SECURITY-02 | PARTIAL | Deterministic parser and canonicality suite passed | Compatible coverage-guided fuzzing and sanitizer campaigns |
| SECURITY-03 | PARTIAL | Core and bridge concurrency tests, eight repeated process-family profiles, and 147 validated requests over 121 seconds with retained and repeatedly opened TCP sessions passed | Multi-hour profiling, instrumented race detector and mobile shutdown tests |
| SECURITY-04 | PARTIAL | Current source and scan fixtures, reachable Git blobs, Windows installer inputs, Android, iOS and extracted Linux payloads passed pattern scan | Hosted refs outside the fetched local references and all evidence types |
| SECURITY-05 | FAIL | Six synthetic privacy fixtures passed. Git metadata contains one non-placeholder author email in six commits reachable from the verified refs | Removing author metadata would rewrite the existing refs and needs separate authorization |
| SECURITY-06 | PARTIAL | Mapped-path native builds, matching clean Windows CLI executable hashes and matching iOS source ZIPs | All other native targets and cross-user builds |
| SECURITY-07 | PARTIAL | Core release signature/sequence tests and staged checksums | Platform distribution signatures and external trust-root artifacts |
| RELEASE-01 | PARTIAL | Version 0.9.0 build 42 aligned. Earlier iOS source and Windows standalone CLI builds reproduced. Current two clean builds of each umbrella CLI were identical on the same host | Windows GUI and Android reproducibility, independent host comparisons, and wrapper comparison |
| RELEASE-02 | PARTIAL | Windows setup candidate compiled and hash verified; exact Windows GUI and CLI smoke; Linux CLI extraction and user-level installation passed in QEMU | Isolated Windows setup install, upgrade and uninstall |
| RELEASE-03 | PARTIAL | Linux CLI, Android APK/AAB and iOS source ZIP staged | Approved platform signing and mobile runtime |
| RELEASE-04 | PARTIAL | SHA-256 manifests, provenance and isolated payload scans; Linux and Windows Cargo inventories and notices | Complete platform licence/SBOM and signed release manifest |
| RELEASE-05 | BLOCKED | Private Git origin `main`, default HEAD and tagged release commit verified over Git | Hosted actions, metadata and release assets. User deferred the GitHub work |
| RELEASE-06 | BLOCKED | Windows installer candidate and other assets staged separately | User deferred publication and the Windows installer release asset |
| RELEASE-07 | PARTIAL | Corrected network verification command and Windows build instructions | Remaining historical script inventory, GitHub release copy and links |
| FINAL-01 | PARTIAL | 55 core tests, five bridge tests, 34 desktop tests plus render fixture, 32 Android tests and lint, three strict Rust lint checks, and CLI package verification passed in the follow-up | Remaining platform/runtime and specialized concurrency evidence |
| FINAL-02 | PARTIAL | Clean Windows/Linux build, patched five-node integration, exact CLI genesis and recovery tests | Exact installer, full app flows and mobile runtime |
| FINAL-03 | PARTIAL | Checklist accounted for and known issues documented | Complete workload and assurance evidence |
| FINAL-04 | PASS | `STATUS.md`, audit report, artifact checksums, and explicit signing and publication status | |
