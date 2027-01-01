# Cairn release status

Cairn 0.10.1 updates Windows Setup, shows installed and setup versions, refreshes shortcuts and adds an uninstall option. Use the new `Cairn-Windows-Setup.exe` once to transition from an older installer. The Windows applications show the version in Settings and in their executable properties. Existing 0.10.0 profiles use the same chains and wallet format.

Cairn 0.10.0 introduced fresh identities and genesis blocks for all networks. Use a new node directory, create a new wallet and reconfigure the miner. Old chain balances and encrypted wallet files belong to the prior networks. The application stores its new profiles separately. See [validation](VALIDATION_REPORT.md) and [protocol](PROTOCOL.md).

The current validation workflow runs a bounded network endurance check against the active protocol, adds Linux storage fault checks, and exercises the privacy scanner on Windows. See [verification entry points](BUILD.md#peer-stability-and-storage-faults) for local commands and the workload that replaces the retired peer-stability script.

The [full-project validation audit](docs/FULL_PROJECT_TEST_AUDIT.md) records run evidence, confirmed findings, fixture changes, measurements and remaining coverage.

The 0.9.12 update separates live wallet progress from previously verified chain work, keeps healthy synchronization sessions, ranks mining providers by tip and response time, and reports distinct P2P peers. See [wallet synchronization](docs/LIVE_WALLET_VALIDATION.md#rebuilt-nodes-and-wallet-heights).

The 0.9.11 update enables signed service discovery by default in Miner and CLI Wallet, extends discovery to scoped local paths, and lets desktop Miner identify a manually entered endpoint’s network. See [automatic discovery](docs/INDEPENDENT_SERVICES.md#automatic-peer-discovery) for scope, trust, and failover.

The 0.9.10 update addresses bootstrap-dependent local peering and misleading wallet heights when a node is rebuilt. The [operator guide](docs/INDEPENDENT_SERVICES.md#automatic-peer-discovery) covers scoped announcement exchange and [wallet synchronization](docs/LIVE_WALLET_VALIDATION.md#rebuilt-nodes-and-wallet-heights) covers the verified checkpoint behavior.

The 0.9.9 wallet update batches compact filters and keeps verified public-chain scanning active on locked Public and Trusted connections. [Wallet synchronization](docs/LIVE_WALLET_VALIDATION.md#locked-wallet-scan) describes the lock boundary and the restart behavior.

Windows Setup now supports in-place upgrades and repair of registered installations. Wallet, Node, and Miner have distinct Phosphor badges. New desktop Node setups enable the three public services while retaining a loopback listener by default. See [build and installation](BUILD.md#windows-installer) for the behavior and regression commands.

The 0.9.7 Node storage update introduces opt-in pruning and a configurable retained block budget. See [storage and recovery](STORAGE.md#optional-pruned-storage).

The 0.9.6 Miner resumes from authenticated local header checkpoints and remembers desktop mining connections. See the [mining persistence record](docs/MINER_PERSISTENCE.md) for recovery, limits, and verification.

The 0.9.5 client update shows wallet scan status and mining chain-check progress in their headers. The desktop unlock dialog uses the standard privacy backdrop without the custom OpenGL pass. See the [client stability record](docs/CLIENT_STATUS_VALIDATION.md).

The 0.9.4 wallet resumes a saved scan after reopening and rolls back displaced history after a chain reorganization. See the [wallet catch-up](docs/LIVE_WALLET_VALIDATION.md#cached-balances-and-verified-headers) record.

The 0.9.3 update gives Node a denser two-column overview at wide widths and starts wallet scans while header verification is still in progress. See the [operator layout](docs/OPERATOR_DASHBOARD_VALIDATION.md) record.

The 0.9.2 update adds saved local Node profiles, per-node traffic on the overview, and stable live measurements in Node and Miner. The [operator update record](docs/OPERATOR_DASHBOARD_VALIDATION.md) describes storage and validation.

The wallet now shows an encrypted cached balance after unlock and reuses locally verified headers across restarts. The [wallet synchronization validation](docs/LIVE_WALLET_VALIDATION.md#cached-balances-and-verified-headers) records the offline, restart, and corruption checks.

## Current engineering audit

The [local audit follow-up](docs/LOCAL_AUDIT_FOLLOWUP.md) records 55 passing core tests, five bridge tests, 34 desktop tests and a render fixture, 32 Android tests, Windows and Linux umbrella CLI rebuilds, and eight repeated network workloads. It covers the block-reply timing fix, interrupted-process recovery and Linux archive faults on the rebuilt package. The earlier installer and standalone packages correspond to the original binary build revision below. Per-file screening, completed checks, open scope and external requirements are tracked in the [audit matrix](docs/AUDIT_CHECK_MATRIX.md).

The verified Android development app, 0.9.0 build 42, was installed and launched on the connected phone after the user authorized replacing the previous regular installation. The previous APK used a different signing certificate. The privacy audit now passes for the published Git refs. A fresh private GitHub clone contained zero occurrences of the flagged address. The [follow-up report](docs/LOCAL_AUDIT_FOLLOWUP.md#git-history-privacy-correction) records that scope. The rebuilt unsigned Windows installer passed checksum verification, and its CLI passed recovery smoke tests. The installer is staged for the private GitHub release.

The worktree audit starts at `3df7a35` with 36 existing changes. Earlier local binary build revision `922951d2486b113e2e4f2d2d6c62af3a162e8dc1` passed 50 core tests, 34 desktop tests, four Rust bridge tests and 32 Android JVM tests. A subsequent core run passed 51 checks. The [engineering audit](docs/ENGINEERING_AUDIT_AND_RELEASE_REPORT.md) records the earlier archive recovery fix, network verification tooling, expanded privacy checks and the three `serde_json` lockfile updates. The earlier Windows, Linux and Android test artifacts and iOS source ZIP are staged with checksums. See the [65-check matrix](docs/AUDIT_CHECK_MATRIX.md) for current outcomes and outstanding gates.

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

## Wallet catch-up and pending activity

The 0.9.1 update uses bounded scan batches and live change notifications for the public WalletSync and explicit Trusted Node paths. The [live wallet validation record](docs/LIVE_WALLET_VALIDATION.md) tracks the verification gates for both trust modes and the client packages.
