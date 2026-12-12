# Cairn requirements and verification map

The current audit maps its 65 checks to source and local evidence in the [engineering audit check matrix](docs/AUDIT_CHECK_MATRIX.md).

| Area | Active source | Verification |
| --- | --- | --- |
| Canonical encoding, issuance, work, timestamps and fork choice | `src/transaction.rs`, `src/ledger.rs`, `src/pow.rs`, `src/lib.rs` | `tests/conformance.rs`, `tests/chain.rs`, `tests/network.rs` |
| Authenticated peer and wallet transport | `src/transport.rs`, `src/node.rs` | `tests/kem.rs`, `tests/transport.rs`, `tests/network.rs`, `tools/check-cairn-tls.ps1` |
| Persistent state and recovery | `src/store.rs` | `tests/chain.rs`, `tools/test-disk-full-linux.sh`, `examples/replay.rs` |
| Wallet encryption, lifecycle, review and broadcast | `src/wallet.rs`, `src/wallet_file.rs`, `src/wallet_client.rs`, `src/payment.rs` | `tests/clients.rs`, core unit tests and native bridge tests |
| Hash-rate measurements and miner lifecycle | `src/pow.rs`, `src/operator.rs`, `examples/profile.rs` | Core proof verification, mining lifecycle tests and recorded profile runs |
| Windows interface and packaging | `wallet-ui/desktop`, `tools/install-wallet-windows.ps1` | Desktop tests and `tools/smoke-desktop.ps1` |
| Android interface, native bridge and packaging | `wallet-ui/android`, `mobile/rust`, `tools/build-android.ps1` | Gradle unit tests, lint, APK and AAB checks, device checks where available |
| iOS interface and native bridge | `clients/ios`, `mobile/rust` | Native Rust tests, macOS simulator workflow and source packaging |
| Signed manifests and rollback floor | `src/release.rs`, `src/release_policy.rs` | `tests/release.rs`, package checksums and privacy scans |

See [VALIDATION_REPORT.md](VALIDATION_REPORT.md) for observed results, omissions and artifact hashes.
