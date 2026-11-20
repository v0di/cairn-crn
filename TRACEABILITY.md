# Requirements and evidence

| Requirement | Implementation | Validation |
| --- | --- | --- |
| Protocol, addresses and consensus | `src/codec.rs`, `src/consensus.rs`, `src/ledger.rs` | `tests/consensus.rs`, legacy interoperability log, Rust mutation campaign |
| Atomic state, work selection and pruning | `src/store.rs` and `chain` CLI | Side branches, equal-work incumbent replay, shorter higher-work reorg, pruned restart, database and data-loss guards |
| Permissionless P2P, discovery and relay | `src/node.rs`, `src/wire.rs` | Six-process test, legacy Rust and Node Testnet relay, partition recovery, oversized framing rejection |
| Authenticated operations and spending | `src/rpc.rs`, `src/wallet.rs`, `src/commands.rs` | Token and frame rejection, independently measured balances, invalid signature and conflicting-spend checks, legacy backup interoperability |
| Efficient memory and useful measurements | Disk UTXOs, bounded redb cache, fixed peer limits and direct write encoding | 5,000-block measurements and fuzz report |
| Native desktop, QR, themes and mining | `desktop/src/main.rs`, `desktop/src/dashboard.rs`, `desktop/src/theme.rs` | M28 Windows preview and startup probe, four desktop tests for amounts, responsive layout, QR quiet zone and balance privacy, and a checksum-verified package. |
| Native file and folder selection | `desktop/src/files.rs`, `desktop/src/main.rs` | Exact selection path and extension tests, encrypted backup and restore through the desktop path dispatch, and Windows picker observations. |
| Desktop action notifications | `desktop/src/main.rs`, `desktop/src/dashboard.rs`, `desktop/src/theme.rs` | Wallet open, backup and restore outcomes, authenticated Regtest status, notification visibility at a 340-pixel viewport, and automatic expiry. |
| Desktop wallet unlock, saved list and creation network | `desktop/src/main.rs`, `desktop/src/saved_wallets.rs`, `desktop/src/create_wallet.rs` | Existing wallet remains locked after browsing and refresh; password authentication, encrypted backup and restore, restart, lock, shortcut isolation and removal, and creation on the chosen network. |
| Wallet chooser in the top bar | `desktop/src/dashboard.rs`, `desktop/src/theme.rs`, `desktop/src/main.rs` | Pointer-event coverage of the wallet control at regular and compact widths and selection of a saved wallet, creation, or restoration. |
| Portable Linux CLI package | `tools/package-linux.ps1`, `tools/demo-linux.sh`, `LINUX.md` | Target-specific OSV inventory, clean build comparison, static ELF inspection, archive checksums, and installed artifact tests in the Linux package CI job. See the validation report for executed runtime scope. |
| Confirmed wallet history across pruning and reorgs | `src/ledger.rs`, `src/store.rs`, `src/rpc.rs`, wallet views | `tests/phone.rs` exercises history beyond retention and pages, and `tests/system.rs` compares reorganised state with replay. |
| Hostname and IP pairing, QR and local signing | `src/phone.rs`, `src/phone_wallet.rs`, desktop and phone views | `tests/phone.rs` checks real TLS and payment, including certificate and hostname mismatch, expired/reused invites, permission limits and revocation. |
| Native applications and JavaScript-free candidate | `mobile/android`, `mobile/ios`, `mobile/rust` | Host bridge and Android QR unit tests, Android package checks, iOS source checks. See the validation report for platform execution gaps. |
| Storage version transition | `tools/test-profile-migration.ps1`, `chain import`, `STORAGE.md` | Previous Rust format rejection, verified archive import and restored balance and history. |
| CI, review, licences and release | `.github/workflows/ci.yml`, `tools`, `REVIEW.md` | Exact Windows runs and advisory records in `evidence/`. Other OS workflows are supplied. |
