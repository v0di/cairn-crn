# Cairn cutover milestones

| Milestone | Verification |
|---|---|
| Canonical protocol, genesis and exact issuance | `cargo test --locked --release --test conformance --test kem` |
| Persistent chain state and rollback | `cargo test --locked --release --test chain`; run the replay workload with a new archive |
| Peer sync, trust and transaction relay | `cargo test --locked --release --test transport --test network`; use disposable loopback listeners |
| Native clients | Run each active Cargo package's tests and strict lint. Build and launch exact Windows, Android and iOS artifacts on qualified platforms |
| Source and artifact delivery | Audit locked dependencies, check binary privacy and hashes, smoke-test packaged binaries and compare clean builds |

See [current status](STATUS.md) and [validation evidence](VALIDATION_REPORT.md).
