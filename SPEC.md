# Rust cutover requirements

## 37 million CRN candidate acceptance

- Authorize exactly 3,700,000,000,000,000 grains by height, with no genesis allocation, no increases between positive rewards, one grain at height 12,640,736, and zero at the next height and beyond. An independent wide-integer oracle must match each positive reward. Reject excess coinbase value and test fee-only blocks and irreversible underclaims.
- Keep Mainnet and Testnet at a 300-second target and isolate all three replacement chains with their own IDs, genesis, prefixes, and profile namespaces. Exercise fresh-node sync and replay, plus rejection of old chain and wallet data using the preceding executable as a source.
- Deliver verifiable packages and a compatibility record with scope, actual observations and platform or security gates. See [Protocol](PROTOCOL.md) and [reset record](docs/NETWORK_RESET_37M.md).

## Cutover requirements carried forward

1. Preserve canonical encodings and the encrypted version 1 wallet backup format. Bind storage, wire, wallet and signature validation to the active network identity. Use new data paths for incompatible transitions.
2. Node, networking, storage, mining, wallet and tests run without Node.js. Use bounded frames, validation work, disk access and connection counts. Persist chain transitions atomically with replay verification independent of derived state.
3. Preserve the useful operator paths across CLI, desktop and mobile. Validate peer discovery, chain sync, transfer, fork selection, restart and recovery with independent processes. Verify encrypted wallet interoperability and local authentication before deployment.
4. Measure release builds on representative workloads. Track advisory, source and artifact review and reproduce builds where tooling allows it. Delete legacy source only after replacement verification. The current installations and their encrypted wallets are separate from the candidate.

## Mobile and history acceptance

- Index selected-chain wallet history by address. Show received, spent and net grains, block position and confirmations. Switch visible history atomically during a reorganisation. Retain history on new pruned profiles and verify it against independent archival replay.
- Connect by hostname or IP and port. Verify the TLS identity and intended network before saving. Keep admin credentials and server private keys out of process arguments and release files. The remote API can query public ledger data and submit signed transactions. It provides no mining, node control or signing operations.
- Provide native Android and iOS applications with shared Rust transaction and wallet logic, encrypted backup compatibility, payment QR, node address entry, receive QR, balances, history and deliberate payment confirmation. Validate native builds and exercise device or simulator flows where available.

## Linux CLI archive acceptance

- Ship the x86-64 CLI as a statically linked ELF with executable permissions, a verified dependency inventory, licence notices and SHA-256 manifests for the archive and its files.
- Compare two isolated builds with the pinned toolchain. From the unpacked archive, run help, start two isolated Regtest nodes, confirm and restore a test payment, and replay both profiles. Run the committed Linux test executables against the archived CLI.

## Desktop wallet refresh acceptance

- Render the six wallet and operator views at compact and desktop widths in the Cairn light and dark palettes. Keep private amounts masked across Overview, Send, and Activity.
- Provide a copyable receiving address and its QR, copyable wallet connection details for eligible nodes, and an explicit mining destination and count.
- Run the native Windows release in an isolated profile and distribute complete source and checksum-verified artifacts without live data or credentials.
- Choose an existing or new wallet file, backup source and destination, and node data directory with the system picker. Cancel without changing the active path. Restore only into a new wallet file.
- Confirm explicit completed wallet actions in a banner that clears automatically. Show node connection success only after an authenticated response, and distinguish a selected folder from a running node.
- Keep the desktop wallet locked until password authentication. Offer per-network saved wallet shortcuts without storing passwords or keys. Create new wallets on the network selected in the creation form.
- Open the saved-wallet, create, and restore choices from the Your wallet control at regular and compact desktop widths.

## M35 wallet refresh and distribution acceptance

- Use one bounded request for a balance and an optional first history page pinned to the same tip. Keep manual actions responsive, and discard stale background responses after switching wallets or networks.
- Use semantic colors and textual labels. Preserve the previous wallet connection if a replacement cannot be saved.
- At the current protocol settings, independently mine and replay an isolated block on Regtest, Testnet, and Mainnet. Verify packaged bytes against their respective checksum and platform records.
- Exercise a full disposable filesystem and demonstrate recovery of unchanged encrypted wallet and chain database files. Record the exact fault and recovery scope.

## Wallet workspace acceptance

- The desktop, Android, and iOS presentation trees are independent of the previous clients. Use the same wallet envelope and address-based wallet protocol.
- Start existing wallets locked. Verify both opening an existing envelope and restoring a backup without changing the original. Changing wallets or networks clears the session and payment review. Account for amount and fee in integer grains.
- Cover desktop layout at its minimum width and a regular width in both themes. Verify payment QR, address-based node connection, failure messages, and lock behavior. Run Android lint, native package checks, and an isolated device or simulator smoke. Run an Xcode simulator build.
- Change the standard launcher for a platform after its native compatibility and startup checks pass. Keep open items and the paths to candidate packages in the validation report.
