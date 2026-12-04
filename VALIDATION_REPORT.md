# Cairn cutover validation

## Environment and baseline

Staged on Windows x86-64 with an Intel Core i5-8265U and the pinned Rust 1.100.0 toolchain. The artifact source revision is a893093d38e84e10ad55522878635dbe8cd3b5d7. Parent revision `e70c5768a81be485ff48777e846a71252334fb5b` predates this cutover and uses a different ledger and connection protocol. The test profiles, wallets, and recovered archives were disposable. Mainnet and Testnet tests were isolated to loopback.

| Check | Observed result |
|---|---|
| `cargo test --locked --offline --release --all-targets --all-features` | 31 passed after archive creation was made atomic. Covered canonical data, NIST vectors, 10,000 wallet keys, exact issuance, chain selection, signed manifests, authenticated networking, and wallet activity across reorg and recovery. |
| `cargo test --locked --offline --release --manifest-path mobile/rust/Cargo.toml` | Three passed, including Android/iOS bridge selection, closed handle behavior, rejected credentials, and encrypted backup restoration to the same address. Host verification. |
| Windows desktop and Linux CLI builds | Windows x86-64 desktop and Linux x86-64 musl CLI built. The installer reproduced the exact Windows executable hashes. The installed desktop rendered the locked Regtest workspace and exited with code 0 in 4.33 s. |
| Cargo OSV inventory, December 4, 2026 | Zero matches across 111 Windows core, 243 Windows desktop, and 125 Android ARM64 resolved packages. This scan used the exact staged lockfiles. The Maven check covered 177 distinct coordinates and reported zero matches. |
| `tools/measure-replay.ps1 -Blocks 64` | Verified all 64 blocks and compared rebuilt indexes. The archive occupied 536,576 bytes. Reopen took 0.158 s and full replay took 22.19 s. Peak sampled working set was 147,124,224 bytes. Concurrent build jobs shared the machine. |

The sandbox initially rejected loopback binds. A serial rerun revealed that libtest could prefix the child node’s readiness record with the test name. The harness now emits the record on a separate line. The six-process test and the separate Mainnet/Testnet test then passed. The final network suite took 29.50 seconds. Three isolated follow-up runs with concurrent host builds finished in 37.94, 66.18 and 64.19 seconds. Peak aggregate working sets were 535.33–536.42 MiB across the test runner and up to six nodes, sampled every 200 ms.

The replay workload uses coinbase-only Regtest blocks at fixed timestamps. Proof-inclusive block acceptance was 446.411 ms at the median and 863.395 ms at p95. The run took 127.123 seconds including mining, database writes, reopen, and full replay. These observations describe a short local archive.

The exact Windows CLI verified all three genesis vectors, mined a Regtest block, reported 5,000,000,000 immature grains, and independently recovered an archive to the same tip. The final build SHA-256 is c052d594bd254398249c66491fcacc5e89f409940da6336d037a31940a35d245.

The Linux CLI ran as UID 65534 in an offline Alpine Linux 6.18.60 x86-64 guest. The package hash check and temporary-prefix installer passed. The same run checked all genesis vectors, mining, balances and archive replay. Filling a disposable tmpfs rejected initialization and recovery, left both destination paths absent, preserved the original archive checksum, and allowed both operations to succeed after space was restored. The guest archive SHA-256 is 397be91a93ee144c95158d3db510ddd3092fb2fa2858bdf4cd582733bd7a58be.

Added an end-to-end shared client test. It generated independent wallet, connection and node identities, rejected an incorrect fingerprint while keeping the valid selection, mined mature funds, verified an exact fee-inclusive debit, prevented double submission, and retrieved the pending transaction and activity.

The first Android JVM run compiled both Android presentations and failed one exact-string recovery-message assertion. The previous recovery message is preserved, and the test also checks the new connection identity and UTXO-limit messages. The final live and preview suites passed 14 tests each. Strict Android lint, both Android ABIs, APK signature verification, APK and ELF 16 KiB alignment, and unsigned AAB validation passed. The phone was left unchanged. A fresh Android API 36 emulator could not boot because the required acceleration driver is absent on this host.

## Reproducibility and artifact evidence

A clean archive of the committed source was rebuilt under a separate source path and build directory. The Windows x86-64 CLI and Linux x86-64 musl CLI matched the original executables byte for byte. The Linux executable SHA-256 is aa1f3b3a885abb5d978dcc0d632d0cb3589fcf36ba629678a32ebeda75ff7ca4. The comparison uses the same pinned toolchains and remapped project, target and registry paths. Byte reproducibility of the GUI and app packages remains unmeasured.

The package contains the resolved Rust inventories and 192 unique licence or notice texts extracted from distributions covering 262 crates. The inventory records 20 crates for which the local source distribution supplied a declaration without a top-level notice text. The Android APK and AAB passed decompressed-entry privacy checks. The Windows payload and iOS source files also passed the package privacy scan.

- [Windows CLI](evidence/cutover/windows-cli.json) and [Windows installed desktop](evidence/cutover/windows-desktop.json)
- [Android packages](evidence/cutover/android-packages.json) and [Maven advisories](evidence/android-maven.json)
- [Clean build hashes](evidence/cutover/reproducibility.json), [network repetitions](evidence/cutover/network.json), and [replay measurements](evidence/cutover/replay.json)
- [Rust licence collection](evidence/cutover/rust-licenses.json)

## Release gates

The iOS source archive was checksummed and scanned. Xcode compilation, signing and device behavior were unavailable on Windows. Android device installation, physical pairing and store signing remain open. Existing desktop and phone installations were preserved.

The node uses archival storage and CPU mining. Pruning, GPU support for the current proof, persistent updater rollback policy, offline balance-cache parity, and large fork endurance are outside the demonstrated feature set. Data-race instrumentation and sanitizer fuzzing were unrun on this host. The core tests exercised 10,000 deterministic parser inputs, but this is distinct from a coverage-guided fuzz campaign. Public operators, public bootstrap routes and sustained wide-area trials were outside the isolated test environment.

See the [engineering review](docs/REVIEW_CUTOVER.md) and [cutover record](docs/CUTOVER.md) for code paths, compatibility and release scope.
