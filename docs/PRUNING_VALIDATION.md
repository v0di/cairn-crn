# Pruning validation and engineering review

The Windows baseline is `e55bda3d751bd956215a866a9f720266e170a1ca` (Cairn 0.9.6). The checkout was clean. Only disposable test databases and loopback nodes are used for the pruning checks.

| Boundary | Review and test |
| --- | --- |
| Creation, mode and limits | `src/store.rs`, `src/node_cli.rs` and `src/bin/cairn-node.rs`. The format and retention record must agree, the limit is checked for zero and overflow, and an existing archive refuses conversion. |
| Block acceptance and fork choice | `src/ledger.rs`, `src/chain_index.rs` and `src/store.rs`. Validation and undo run unchanged. A single redb transaction updates the committed tip, indexes, body storage, and pruning cursor. |
| Restart and recovery | `tests/network.rs` includes reopening, changing the saved limit, abrupt process exit after a reorg, recovery to a separate destination, source equality, and compaction. |
| Peer interoperability | `src/node.rs` and `tests/network.rs`. A pruned node starts from genesis and validates bodies from an archival peer. A lagging peer fails clearly on discarded data and can continue with an archive. Existing protocol framing and admission apply. |
| Wallet interoperability | `src/light_wallet.rs`, `src/wallet_public.rs` and `tests/network.rs`. Compare independent grain totals, retain the existing filter policy, refuse a complete balance when a matched body is missing, and finish the scan with an archival source. |
| Desktop and CLI | Test the CLI against actual storage and pass saved settings through the desktop launch configuration, catalog, and worker. Inspect the confirmed mode and retained bytes separately from physical file size. |
| Project audit | Use the CI matrix for the supported packages. Run the release smoke checks, repository privacy fixtures, locked dependency inventory, and isolated network and storage tests. Platform-specific results belong in the release evidence. |

## Focused baseline

On Windows, `cargo test --release --locked --offline --test network pruned_node_ -- --nocapture` passed in 104.62 seconds before the 0.9.7 version bump. The 1 MiB profile synchronized to height 6, discarded five earlier block bodies, and matched the archive’s wallet balance of 127,999,744 grains when an archival peer supplied historical bodies. The pruned node reorganized to height 7 across the discarded blocks and independently reported a zero balance on the winning fork. The recovered copy retained that tip and its resized 2 MiB configuration.

## Dependency and audit notes

The December 20, 2026 advisory query covered 471 distinct package/version records across all three Rust lockfiles. The matches were three informational maintenance notices for standalone packages used by the Linux file-dialog stack. They were merged into newer zbus releases. There is no patched version of the standalone crates listed by RustSec. See [zvariant](https://rustsec.org/advisories/RUSTSEC-2026-0370.html), [zbus_names](https://rustsec.org/advisories/RUSTSEC-2026-0371.html), and [zvariant_derive](https://rustsec.org/advisories/RUSTSEC-2026-0372.html). No new dependency is required for pruning.

A retained-data check cannot reconstruct transactions in deleted bodies. Observe the distinction between redb integrity, available proof and filter checks, and full historical replay. An archival source is necessary for independent validation from genesis after historical pruning. See [storage instructions](../STORAGE.md#optional-pruned-storage).
