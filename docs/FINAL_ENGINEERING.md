# Cairn 0.9 engineering review

The Windows baseline at `c821f2bfa4dec9fb19f8333031e41f090fa0f949` passed all 31 tests with `RUST_TEST_THREADS=1 cargo test --offline --locked --release --all-targets --all-features`. The Windows, Android and iOS clients keep their existing package identities and share one Rust core. The consensus and transport specifications are in [PROTOCOL.md](../PROTOCOL.md) and [CONNECTION.md](../CONNECTION.md).

| Finding | Correction | Regression |
| --- | --- | --- |
| Android started an auxiliary watcher without the selected connection identity. Its unauthenticated requests could not deliver balance or activity updates. | All clients use a single authenticated wallet refresh. The node reads its tip, balance and first activity page together. Unchanged revisions omit private data. | `tests/clients.rs` exercises tip agreement, unchanged responses, mempool changes and locked access. |
| A wallet envelope could change after selection and before payment authorization. | Acquire the shared wallet mutation lock and validate the current encrypted envelope and identity during authorization. | Wallet integration tests exercise signing, authenticated balances and locked access. |
| Closing a native session could race with a previously retrieved handle. | Mark it closed before cleanup. Admit one request at a time, then release wallet secrets after already admitted work completes. | The Rust bridge tests close while another thread holds the live workspace lock, rejects new requests and checks resource release. |
| Stateless release verification had no rollback floor. | Provision the trusted root and platform, and atomically advance the highest accepted sequence after artifact verification. | `tests/release.rs` exercises payload substitution, damaged state, a valid retry, conflicting release metadata and a lower signed sequence. |
| The iOS notification screen called native commands that did not exist. | Remove the inactive screen and retain feedback on the actions that produce it. | Source review. Simulator and deployment coverage are tracked separately. |

## Release trust

`cairn init-release-policy POLICY ROOT_KEY_HEX ROOT_VERSION MIN_SEQUENCE` provisions a verified SLH-DSA root for the current platform. `cairn accept-release POLICY MANIFEST SIGNATURE ARTIFACT` verifies the manifest and artifact on disk before advancing the sequence. Use an operator-controlled directory. Someone who can replace the entire local policy file can also roll it back. The two commands verify packages without installing them. The candidate packages use SHA-256 checksums. Distribution needs provisioned signing material and an independently authenticated public root.

## Cleanup ledger

Four legacy node processes were stopped through their own administrative shutdown command. Local cleanup removed 219 files from six Desktop profiles, four encrypted legacy envelope paths and two retired application data trees. The obsolete wallets' four intent directories contained 12 additional files. The Desktop staging package and its workflow accounted for 72 additional obsolete files. The active repository removed 12 retired Android source files, three SHA-256 mining prototype files and three superseded packaging or GPU scripts after checking their history and dependencies. Earlier revisions remain in ordinary Git history. No archival branch or public release was created.

After verifying the installed desktop shortcut and the replacement package, cleanup removed three retired binary-only installations, seven older Desktop distribution folders, the previous archive and its matching checksum. Fourteen audit files tied exclusively to the retired protocol were removed from the active source tree after an exact reference and provenance check. Existing Git tags, historical evidence outside that scope, and any unclassified local copies remain outside the verified deletion set.

See [VALIDATION_REPORT.md](../VALIDATION_REPORT.md) for results linked to the tested build. Historical measurements apply to their recorded workloads and revisions.
