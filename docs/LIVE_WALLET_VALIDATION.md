# Live wallet validation

The update starts from the published Cairn 0.9.0 revision `00255876c4d4172fa85f19a1d71532f839f6d841`. The changes cover the shared wallet engine, the WalletSync service, Windows and Android, and the iOS source. The validation uses disposable Regtest wallets and nodes.

## Acceptance checks

| Area | Verification |
| --- | --- |
| Catch-up | Grow the chain beyond one eight-block scan batch, check that partial progress is reported without offering a spendable view, then check the final balance against independently calculated rewards. |
| Trusted node | Receive a pending transaction from one configured node. An incoming 1.25 CRN is pending and the spendable balance is still zero. A refresh using the known revision returns unchanged. |
| Public mode | One identity cannot complete the two-node scan. Once both authenticated identities relay the transaction, show it as pending. After a mined confirmation, the pending amount returns to zero and the confirmed balance becomes 1.25 CRN. |
| Outgoing funds | The sender reserves the full input, reports the exact amount and fee in Activity, rejects a duplicate approval, and removes the reservation after a verified confirmation. |
| Client packages | Verify Windows desktop tests and installer payload, Android unit tests and lint for the existing variants, APK integrity, and iOS source compatibility where the platform tools are available. |

## Commands and initial findings

Use `RUST_TEST_THREADS=1 cargo test --release --locked --test clients -- --nocapture` for the isolated wallet fixtures. The existing CI uses serial execution for this suite. Two parallel tests initially exercised the shared KDF admission guard and received `wallet-kdf-busy`. The initial serial run resolved that contention and exposed a fixture assertion that expected scanning to start in the very first header round. The fixture now allows the header phase to complete before requiring an eight-block intermediate scan.

The serial 0.9.1 run passed all four tests in 74.48 seconds on Windows x64 with Rust 1.100.0. In the disposable loopback Regtest fixture, the already synchronized single trusted-node wallet showed the pending payment 1.05 seconds after starting the sender's authorized submission. After adding the second source, the receiver completed its new two-source scan and showed the pending payment in 3.46 seconds. These are single observed runs. The first includes signing and submission, and the second includes rescanning after the trust-mode change.

The subsequent serial `cargo test --release --locked --offline --all-targets --all-features -- --nocapture` passed 55 tests, including the five-node synchronization and reorganization scenario. Strict Clippy passed with `cargo clippy --release --locked --offline --all-targets --all-features -- -D warnings`. The repeat wallet fixture observed 0.96 seconds with the trusted node and 2.77 seconds after the two-source rescan.

The Windows update helper passed 12 deterministic checks covering version ordering, release metadata, download origin, attachment size and checksum handling. With the official GitHub release still at 0.9.0, the helper declined it when run with a simulated current version of 0.9.1. It then downloaded that real release, positively verified the exact SHA-256 advertised by GitHub, and installed the package into an isolated test directory with Windows integration disabled when run with a simulated current version of 0.8.99. The launch check used the already released installer. Selective components and uninstall are tested separately against the new installer.

Windows packaging also requires the native tests and release build in `wallet-ui/desktop/Cargo.toml`. Android uses `tools/build-android.ps1` with the pinned Android NDK. Confirmed synchronization with older WalletSync servers uses the existing status and compact filter commands. Pending data is unavailable unless the endpoint supports the new commands and the configured trust policy is satisfied.
