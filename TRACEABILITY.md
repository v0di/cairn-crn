# Requirements and evidence

| Requirement | Implementation | Validation |
| --- | --- | --- |
| Exactly 37 million CRN and monotonic issuance | `src/consensus.rs`, `src/ledger.rs`, `PROTOCOL.md` | `tests/issuance.rs` independent per-height budget oracle and boundary vectors, ledger fee and coinbase tests |
| Five-minute targets and clear pre-launch separation | `src/consensus.rs`, `src/commands.rs`, `src/node.rs`, `docs/NETWORK_RESET_37M.md` | Genesis nonce search in `tests/consensus.rs`, previous executable isolation in `tools/test-37m-reset.ps1`, three-network sync and replay in `tools/verify-networks.ps1` |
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
| Native applications and Rust implementation | `mobile/android`, `mobile/ios`, `mobile/rust` | Host bridge and Android unit tests, Android package checks, iOS source checks and simulator build. See the validation report for device execution. |
| Same-tip wallet refresh and replacement pairing | `src/node.rs`, `src/rpc.rs`, `src/phone_wallet.rs`, `src/store.rs`, desktop and phone views | `tests/phone.rs` compares pending and confirmed values on real TLS. A desktop regression checks lock against late reads. `examples/measure_wallet.rs` compares latency. |
| Three isolated network identities and monetary schedule | `src/consensus.rs`, `PROTOCOL.md`, `ECONOMICS.md` | `tests/consensus.rs` uses independent subsidy totals. `tools/verify-networks.ps1` mines and replays one block in each network and tests network rejection. |
| Verified Windows release and export | `tools/package.ps1`, `tools/assemble-desktop.ps1`, `tools/install-local.ps1` | Separate clean CLI binary builds, exact packaged system tests, desktop startup and manifests, staged Desktop export. |
| Storage exhaustion and wallet recovery | `tools/test-disk-full-linux.sh`, `tools/test-linux-vm.ps1`, store and wallet | An unprivileged Linux guest sees real ENOSPC from both operations, hashes the pre-existing files, frees space, replays the chain and restores the address. |
| Extended node resource measurement | `tools/demo.ps1 -Nodes 5 -TransferRounds 24` | Five processes verify relay and the selected tip each round, then compare recovered balance and replay. The output records poll samples, working set and database growth. |
| Signed-spend and framed-wire fuzzing | `examples/fuzz.rs` | The profile-backed mode mutates a valid spend, a block, framed wire messages and an invitation, using a signed-spend approval oracle and a canonical framing comparison. |
| Storage version transition | `tools/test-profile-migration.ps1`, `chain import`, `STORAGE.md` | Previous Rust format rejection, verified archive import and restored balance and history. |
| CI, review, licences and release | `.github/workflows/ci.yml`, `tools`, `REVIEW.md` | Windows, Linux and macOS results and advisory records in the validation report. |
| Bounded desktop mining and GPU result verification | `desktop/src/mining.rs`, `desktop/src/sha256.wgsl` | Static shader checks, nonce and cancellation tests, a hardware parity and timing test, and isolated node submission. |
| Password visibility | Desktop, Android and iOS wallet forms | Masked and revealed text rendering and remasking on desktop focus loss. Android packages and iOS build coverage are recorded in the validation report. |
| Duplicate block bodies after pruning | `src/store.rs` | `fork_pruning_corruption_and_format_guard` checks both storage modes, a genuine repeat and unchanged state after a mismatched body. |
| Fragmented spendable balance and responsive activity cards | `src/rpc.rs`, `src/wallet.rs`, `desktop/src/main.rs`, `desktop/src/dashboard.rs`, `desktop/src/theme.rs` | The loopback payment test distinguishes a shortfall from the input limit and uses an eligible later page. Rendering tests verify card information and masked amounts at narrow and wide widths. |
| Peer churn and idle connections | `tools/test-peer-churn.ps1`, `src/node.rs` | An isolated node maintains its tip and administrative availability through held connections and repeated opens and closes. The script samples memory and independently verifies replay after shutdown. |

## Wallet workspace

| Requirement | Implementation | Verification |
| --- | --- | --- |
| Original native applications | `clients/desktop`, `clients/android`, `clients/ios`, `clients/branding` | Desktop offscreen rendering and packaging, Android lint and build, iOS source and Xcode gate |
| Open and recover existing wallets | `src/wallet_client.rs`, `mobile/rust/src/lib.rs` | `tests/wallet_workspace.rs`, mobile bridge host tests and Android instrumentation |
| Node invitation, exact review, confirmation | `src/phone_wallet.rs`, `src/store.rs`, `src/wallet.rs` | `tests/phone.rs` and isolated interruption test |
| QR image import and safe packaging | `clients/desktop/src/scan.rs`, `tools/package-wallet-workspace.ps1` | PNG decode test, bounds checks, archive checksums and privacy scan |

## Wallet 0.6.1

| Requirement | Implementation | Verification |
| --- | --- | --- |
| Themed credentials, responsive amount display, and project icon | `wallet-ui/desktop/src`, `wallet-ui/desktop/build.rs`, `wallet-ui/android/src`, `branding/mountain.svg` | Native Windows screenshots, extracted executable icon, Android lint and unit tests, and Android bundle inspection. |
| Keep a working node selected when an alternative is offline | `src/wallet_client.rs` | `selecting_an_offline_saved_node_keeps_the_working_connection` |
| Retry temporarily inadmissible blocks at a bounded cadence | `src/node.rs`, `WIRE.md` | `peer_retries_a_future_block_when_its_timestamp_becomes_acceptable`, peer churn, and five-node convergence run |
| Detect disagreement between the owner index and canonical coins | `src/store.rs`, `STORAGE.md` | `corrupted_wallet_index_fails_reads_and_cannot_be_silently_repaired_by_a_fork` |
| Coordinated Windows and Android artifacts | `tools/package-wallet-ui.ps1`, `tools/verify-android.ps1` | Windows isolated startup, package privacy scan, Android signature and 16 KiB alignment, and bundletool validation |

## Wallet 0.6.2

| Requirement | Implementation | Verification |
| --- | --- | --- |
| Stable status and last known network details | `wallet-ui/desktop/src/main.rs`, `WalletActivity.java` | Desktop disconnect snapshot regression, Android build and strict lint |
| Focused wallet actions and auto-lock | `wallet-ui/desktop/src/dialogs.rs`, `src/wallet_client.rs` | Reselecting the active wallet preserves its session. Idle expiry removes private data on the current page. |
| Cached pairing QR and integrated node controls | `wallet-ui/desktop/src/operator.rs`, `model.rs`, `qr.rs` | Isolated CLI-backed node startup, TLS phone pairing, mining, and shutdown |
| CPU and GPU mining | `desktop-shared/mining.rs`, `desktop-shared/sha256.wgsl` | Static shader validation, nonce boundaries, and hardware CPU/GPU parity |
| Compact surfaces, solid icons, balance maturity | `wallet-ui/desktop/src/style.rs`, `Ink.java`, `WalletPane.java` | Desktop fixture captures and Android build, lint, and JVM tests |

## Wallet 0.6.7

| Requirement | Implementation | Verification |
| --- | --- | --- |
| Register a running or stopped profile without selecting it | `src/store.rs`, `src/rpc.rs`, `src/wallet_client.rs` | `saving_local_profiles_preserves_selection_and_persists_stopped_nodes` |
| Run saved nodes concurrently across networks | `wallet-ui/desktop/src/operator.rs`, `model.rs` | `starts_multiple_nodes_without_switching_the_wallet` runs three real node processes while the wallet remains on Testnet |
| Show one saved-node list and select any running profile | `wallet-ui/desktop/src/routes.rs`, `model.rs`, `dialogs.rs` | Native 420 px and 1280 px fixtures, explicit Mainnet and Regtest selection, and a failed selection that preserves the original context |
| Keep offline network selection and inspect saved profiles | `wallet-ui/desktop/src/routes.rs`, `dialogs.rs` | Settings and details fixtures, with local catalog persistence tests |

## Wallet 0.6.8 engineering review

| Requirement | Implementation | Verification |
| --- | --- | --- |
| Retry a payment after incorrect credentials with the same review | `src/phone_wallet.rs` | `workspace_pairs_and_authorizes_an_exact_payment_through_the_existing_gateway` reproduces the old failure, authorizes one payment on retry, and rejects duplicate authorization |
| Drop old Android payment views on node changes and report the result of backup close | `wallet-ui/android/src/main/java/org/cairn/wallet/WalletActivity.java` | Native build, strict lint, and core context tests. Provider and physical phone interaction remain unverified |
| Check the primary release version and maintain separate legacy metadata | `wallet-release.json`, `tools/check-wallet-release.ps1` | Positive and negative manifest checks, 0.6.8 build 24 APK metadata, and exact candidate package hashes |
| Verify profile compatibility and operate under local load | `tools/test-profile-migration.ps1`, `tools/test-peer-churn.ps1`, `tools/demo.ps1` | Same-format replay and restore, two bounded churn runs, and two five-node payment workloads |

The remaining rows and platform boundaries are in [the engineering review](ENGINEERING_REVIEW.md).
