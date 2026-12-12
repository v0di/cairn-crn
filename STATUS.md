# Cairn release status

## Current engineering audit

The worktree audit starts at `3df7a35` with 36 existing changes. Local binary build revision `922951d2486b113e2e4f2d2d6c62af3a162e8dc1` passed 50 core tests, 34 desktop tests, four Rust bridge tests and 32 Android JVM tests. The follow-up core suite passed all 51 checks. The [current engineering audit](docs/ENGINEERING_AUDIT_AND_RELEASE_REPORT.md) records the archive recovery fix, current network verification tooling, expanded privacy checks, and the three `serde_json` lockfile updates. Windows, Linux and Android test artifacts and the iOS source ZIP are staged with checksums. Distribution signatures, mobile runtime evidence and publication are separate gates. See the [65-check matrix](docs/AUDIT_CHECK_MATRIX.md) for the current outcomes.

## Earlier validation

The local source adds address-only public connections, persisted peer pins,
and explicit first-contact review in Wallet and Miner. The Windows core suite
and its focused reruns covered 45 passing tests, and the Windows desktop suite
passed 34 tests. See [address-based connections](docs/IP_CONNECTIONS.md) for
the protocol, migration, verification commands, and platform limits.

The [operator application validation](docs/OPERATOR_INSPECTORS_VALIDATION.md) records the current Node and Miner changes, Desktop distribution, verification evidence, and remaining scope.

The current application and node share one Rust core. The normal desktop, Android and iOS package identities are unchanged. The current chain uses a new genesis and network identifier on each network. Legacy wallets and chain databases cannot be opened as current ones.

- The final engineering pass starts from `c821f2bfa4dec9fb19f8333031e41f090fa0f949`. The baseline Windows release suite passed all 31 tests.
- Wallet refresh, native session lifetime and signed release acceptance were hardened. The [engineering record](docs/FINAL_ENGINEERING.md) contains the changes, compatibility notes and cleanup ledger.
- Four retired node processes were shut down before deleting confirmed obsolete files. The cleanup does not authorize a public network deployment.
- See the [validation report](VALIDATION_REPORT.md) for results tied to the exact tested revision and artifacts. Candidate packaging, production signing and publication have separate gates.
- The [desktop presentation restoration](docs/DESKTOP_PRESENTATION.md) reuses the pre-cutover design against the current Rust core and records its verification scope.
- The [December client pass](docs/APP_REFINEMENT_AUDIT_REPORT.md) records changes to Activity stability, wallet refresh, QR reuse and keyboard layout. Its platform-specific test and artifact results are tracked in the validation report.
- The [presentation parity pass](docs/PRESENTATION_PARITY.md) follows the original node and wallet dialogs, restores local profile management and documents the source of the node details displayed by each client.

## Original pre-cutover source restoration

The source reference is `e70c5768a81be485ff48777e846a71252334fb5b`. The active desktop package now builds the restored original native views through `wallet-ui/desktop/src/main.rs`. The replacement views were removed. Android's original saved-node component and wallet chooser are restored. The current protocol and wallet and archive formats are in use. The per-file record and validation results are in [Original Cairn client restoration](docs/ORIGINAL_CLIENT_RESTORATION.md).

## Independent products work

Implementation started at `807c04b`. The new opt-in node services and independent Node, Wallet, and Miner commands are under validation. Existing installed clients and live profiles are outside this cutover. See the [independent services implementation record](docs/INDEPENDENT_SERVICES.md) for the protocol additions, local verification boundary, test results, and remaining acceptance gates.

The redesigned Windows desktop Miner has an optimized local executable and six native screenshots. The [desktop tools record](docs/INDEPENDENT_SERVICES.md#desktop-tools) lists the artifact paths and layout checks.

Use the Desktop `cairn` checkout for project work. The standalone desktop executables, CLI packages, Android development builds and Miner previews are collected under `dist/independent`.

## Independent app follow-up

The Node dashboard and setup flows use the shared desktop suite design. The Wallet clients now have public wallet-sync and single trusted-node modes alongside existing authorized endpoints. The [follow-up record](docs/INDEPENDENT_APP_FOLLOWUP.md) lists the source, verification boundary, and remaining gates.

The follow-up passed 34 optimized core tests and 30 desktop tests. Both Android variants passed 16 unit tests each. The rebuilt Windows executables launched and closed successfully. The Desktop packages and native previews have verified checksums. Handset and iOS runtime validation, persistent lightweight synchronization, and automatic re-reservation after a payment reorganization remain open.

## Connectivity and transfer pass

The Node desktop source now manages multiple local sessions and shows each profile on its own card. Wallet, Node, and Miner use shared encrypted TCP counters. See the [connectivity and transfer record](docs/CONNECTIVITY_AND_TRAFFIC.md) for measurement semantics, testing, and open items.

The connectivity and transfer pass passed 37 core tests, 31 desktop tests, and 32 Android checks across live and preview. That pass shipped Windows apps, Android packages, and node-card screenshots. Address-only first contact is covered by the later [connection update](docs/IP_CONNECTIONS.md).
