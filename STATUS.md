# Cairn release status

The current application and node share one Rust core. The normal desktop, Android and iOS package identities are unchanged. The current chain uses a new genesis and network identifier on each network. Legacy wallets and chain databases cannot be opened as current ones.

- The final engineering pass starts from `c821f2bfa4dec9fb19f8333031e41f090fa0f949`. The baseline Windows release suite passed all 31 tests.
- Wallet refresh, native session lifetime and signed release acceptance were hardened. The [engineering record](docs/FINAL_ENGINEERING.md) contains the changes, compatibility notes and cleanup ledger.
- Four retired node processes were shut down before deleting confirmed obsolete files. The cleanup does not authorize a public network deployment.
- See the [validation report](VALIDATION_REPORT.md) for results tied to the exact tested revision and artifacts. Candidate packaging, production signing and publication have separate gates.
- The [desktop presentation restoration](docs/DESKTOP_PRESENTATION.md) reuses the pre-cutover design against the current Rust core and records its verification scope.
