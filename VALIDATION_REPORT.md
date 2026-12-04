# Cairn cutover validation

## Environment and baseline

Staged on Windows x86-64 with an Intel Core i5-8265U and the pinned Rust 1.100.0 toolchain. Parent revision `e70c5768a81be485ff48777e846a71252334fb5b` predates this cutover and uses a different ledger and connection protocol. The test profiles, wallets, and recovered archives were disposable. Mainnet and Testnet tests were isolated to loopback.

| Check | Observed result |
|---|---|
| `cargo test --locked --offline --release --all-targets --all-features` | 29 passed on the first complete run. Covered canonical data, NIST vectors, 10,000 wallet keys, exact issuance, chain selection, signed manifests, authenticated networking, and wallet activity across reorg and recovery. |
| `cargo test --locked --offline --release --manifest-path mobile/rust/Cargo.toml` | Three passed, including Android/iOS bridge selection, closed handle behavior, rejected credentials, and encrypted backup restoration to the same address. Host verification. |
| Windows desktop and Linux CLI builds | Windows x86-64 desktop and Linux x86-64 musl CLI built. Desktop launch produced a window handle. The first external close check timed out. |
| Cargo OSV inventory, December 4, 2026 | Zero matches across 111 Windows core, 243 Windows desktop, and 125 Android ARM64 resolved packages. This scan used the exact staged lockfiles. |
| `tools/measure-replay.ps1 -Blocks 64` | Verified all 64 blocks and compared rebuilt indexes. The archive occupied 536,576 bytes. Reopen took 0.158 s and full replay took 22.19 s. Peak sampled working set was 147,124,224 bytes. Concurrent build jobs shared the machine. |

The sandbox initially rejected loopback binds. A serial rerun revealed that libtest could prefix the child node’s readiness record with the test name. The harness now emits the record on a separate line. The six-process test and the separate Mainnet/Testnet test then passed. The network suite took 43.68 seconds with concurrent work on the host.

The replay workload uses coinbase-only Regtest blocks at fixed timestamps. Proof-inclusive block acceptance was 446.411 ms at the median and 863.395 ms at p95. The run took 127.123 seconds including mining, database writes, reopen, and full replay. These observations describe a short local archive.

## Release gates

The exact-source audit, extended adversarial workload, disk exhaustion, platform signing and store build qualification are separate gates. The archive is archival only, GPU mining for the revised proof remains unavailable, and the original desktop presentation is retired in this staging source. The receive and spending flows use the new wallet format. Active desktop and phone installations remain outside this staging checkout.

See the [engineering review](docs/REVIEW_CUTOVER.md) and [cutover record](docs/CUTOVER.md) for code paths, compatibility and release scope.
