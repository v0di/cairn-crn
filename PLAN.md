# Cairn cutover milestones

The [engineering audit](docs/ENGINEERING_AUDIT_AND_RELEASE_REPORT.md) records the current evidence and release gates. Keep new runs on disposable profiles and use `RUST_TEST_THREADS=1` for the full core suite.

| Milestone | Verification |
|---|---|
| Canonical protocol, genesis and exact issuance | `cargo test --locked --release --test conformance --test kem` |
| Persistent chain state and rollback | `cargo test --locked --release --test chain`; run the replay workload with a new archive |
| Peer sync, trust and transaction relay | `cargo test --locked --release --test transport --test network`; use disposable loopback listeners |
| Native clients | Run each active Cargo package's tests and strict lint. Build and launch exact Windows, Android and iOS artifacts on qualified platforms |
| Source and artifact delivery | Audit locked dependencies, check binary privacy and hashes, smoke-test packaged binaries and compare clean builds |
| Harden the current release | Verify conditional wallet refresh, native close admission, parser campaigns and persisted release sequence. See the [engineering record](docs/FINAL_ENGINEERING.md). |
| Confirm cutover cleanup | Match retired data and modules to the prior protocol before removal. Confirm the Desktop checkout and GitHub source agree with the tested revision. |
| Independent product clients and services | Run the service, light-chain and cross-node submission tests. Verify portable packages and app separation before changing installed clients or release defaults. See [the acceptance matrix](docs/INDEPENDENT_SERVICES.md#acceptance-gates-still-open). |

See [current status](STATUS.md) and [validation evidence](VALIDATION_REPORT.md).
