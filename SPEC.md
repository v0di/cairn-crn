# Cairn requirements and acceptance evidence

The [ledger protocol](PROTOCOL.md), [connection protocol](CONNECTION.md), and [threat model](THREAT_MODEL.md) define Cairn. Network and storage incompatibilities are in the [cutover record](docs/CUTOVER.md).

| Requirement | Implementation and verification |
|---|---|
| Canonical identity, amount and signatures | `src/crypto.rs`, `src/transaction.rs`, `tests/conformance.rs` |
| Exact issuance, deterministic difficulty and cumulative work | `src/ledger.rs`, `src/pow.rs`, `tests/chain.rs`, `tests/conformance.rs` |
| Active UTXOs, undo, activity and full replay | `src/store.rs`, `src/chain_index.rs`, `tests/chain.rs`, `tests/network.rs` |
| Optional body pruning | Fully validate every block, atomically enforce the retained-body budget, reopen and recover the pruned format, reorg across discarded blocks, and verify wallet and archival fallback on isolated nodes in `tests/network.rs`. |
| Transport, authorization and peer discovery | `src/transport.rs`, `src/hybrid_tls.rs`, `src/discovery.rs`, `src/node.rs`, `tests/transport.rs`, `tests/kem.rs`, `tests/network.rs` |
| Encryption and payment authorization | `src/wallet.rs`, `src/wallet_file.rs`, `src/payment.rs`, `src/wallet_client.rs`, `tests/chain.rs`, `tests/network.rs` |
| Wallet clients | `wallet-ui/desktop`, `wallet-ui/android`, `clients/ios`, `mobile/rust` |
| Authenticity and distribution | `src/release.rs`, `src/release_policy.rs`, `tests/release.rs`, release metadata checker and [validation](VALIDATION_REPORT.md) |
| Coherent wallet refresh | `src/node.rs`, `src/wallet_client.rs`, `tests/clients.rs` |
| Canonical parser campaign and native session race | `tests/parsers.rs`, `mobile/rust/src/lib.rs` |

Acceptance requires observed tests for the actual artifact and platform. A listed implementation path does not count as passing evidence.
