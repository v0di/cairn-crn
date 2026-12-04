# Cutover engineering review

The review focused on the code moved into the default Rust package and on the three active client packages. Earlier reviews in this repository describe their own revisions.

| Area | Finding or decision | Evidence |
|---|---|---|
| Archival capacity | Replaced the fixed-size in-memory active store with atomic redb indexes. Full verification reconstructs all indexes from canonical blocks. | `src/store.rs`, `src/chain_index.rs`, `tests/chain.rs`, `tests/network.rs` |
| Wallet history | Store confirmed movements with atomic undo and show pending movements from the checked mempool. Bind history pagination to the selected tip. | `src/ledger.rs`, `src/node.rs`, `tests/network.rs` |
| Payment state | Complete fallible mempool calculations before reserving inputs. Serialize per-wallet outbox submission and reconciliation. Report an unknown outcome if the node or local receipt cannot be confirmed. | `src/node.rs`, `src/wallet_client.rs` |
| Wallet file integrity | Unlock uses the same authenticated bytes it checks. Deletion first moves the encrypted wallet into a same-directory quarantine. A settings failure restores without overwriting another file or leaves the recoverable quarantine. | `src/wallet_session.rs`, `src/wallet_client.rs` |
| Native boundary | Limited first-party unsafe code to the iOS C pointer contract. Bound incoming lengths, limit active handles, free owned responses once, and use the same command dispatcher as Android. | `mobile/rust/src/lib.rs` |
| Network transport | Keep the mandatory hybrid TLS exchange and the separate ML-DSA identity proofs. Test a real listener and refuse incorrect identity pins or unapproved services. | `src/hybrid_tls.rs`, `src/transport.rs`, `tests/kem.rs`, `tests/transport.rs` |
| Release | Verify canonical artifact metadata and signatures with an explicit trusted root. OS and store signing have their own trust boundaries. | `src/release.rs`, `tests/release.rs`, `tools/package-release.ps1` |

The [validation report](../VALIDATION_REPORT.md) separates observed checks from capabilities that have yet to be exercised on this revision.
