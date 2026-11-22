# Rust cutover requirements

1. Keep the existing Cairn protocol, all three genesis IDs, addresses and encrypted version 1 wallet backup format. Verify against committed vectors and live archival exports. Use new data paths for format changes.
2. Node, networking, storage, mining, wallet and tests run without Node.js. Use bounded frames, validation work, disk access and connection counts. Persist chain transitions atomically with replay verification independent of derived state.
3. Preserve the useful operator paths across CLI, desktop and mobile. Validate peer discovery, chain sync, transfer, fork selection, restart and recovery with independent processes. Verify encrypted wallet interoperability and local authentication before deployment.
4. Measure release builds on representative workloads. Track advisory, source and artifact review and reproduce builds where tooling allows it. Delete legacy source only after replacement verification. The current installations and their encrypted wallets are separate from the candidate.

## Mobile and history acceptance

- Index selected-chain wallet history by address. Show received, spent and net grains, block position and confirmations. Switch visible history atomically during a reorganisation. Retain history on new pruned profiles and verify it against independent archival replay.
- Pair over explicit hostname or IP with an expiring, one-use invitation. Verify an application-scoped TLS identity and the intended network. Keep pairing secret and admin credentials out of process arguments and release files. The remote API can query public ledger data and submit signed transactions. It provides no mining, node control or signing operations.
- Provide native Android and iOS applications with shared Rust transaction and wallet logic, encrypted backup compatibility, camera QR and manual pairing, receive QR, balances, history and deliberate payment confirmation. Validate native builds and exercise device or simulator flows where available.

## Linux CLI archive acceptance

- Ship the x86-64 CLI as a statically linked ELF with executable permissions, a verified dependency inventory, licence notices and SHA-256 manifests for the archive and its files.
- Compare two isolated builds with the pinned toolchain. From the unpacked archive, run help, start two isolated Regtest nodes, confirm and restore a test payment, and replay both profiles. Run the committed Linux test executables against the archived CLI.

## Desktop wallet refresh acceptance

- Render the six wallet and operator views at compact and desktop widths in the Cairn light and dark palettes. Keep private amounts masked across Overview, Send, and Activity.
- Provide a copyable receiving address and its QR, a separate expiring phone-pairing QR for eligible nodes, and an explicit mining destination and count.
- Run the native Windows release in an isolated profile and distribute complete source and checksum-verified artifacts without live data or credentials.
- Choose an existing or new wallet file, backup source and destination, and node data directory with the system picker. Cancel without changing the active path. Restore only into a new wallet file.
- Confirm explicit completed wallet actions in a banner that clears automatically. Show node connection success only after an authenticated response, and distinguish a selected folder from a running node.
- Keep the desktop wallet locked until password authentication. Offer per-network saved wallet shortcuts without storing passwords or keys. Create new wallets on the network selected in the creation form.
- Open the saved-wallet, create, and restore choices from the Your wallet control at regular and compact desktop widths.

## M35 wallet refresh and distribution acceptance

- Use one bounded request for a balance and an optional first history page pinned to the same tip. Keep manual actions responsive, and discard stale background responses after switching wallets or networks.
- Use semantic colors and textual labels. Preserve the previous local phone pairing if a replacement cannot be saved.
- At the current protocol settings, independently mine and replay an isolated block on Regtest, Testnet, and Mainnet. Verify packaged bytes against their respective checksum and platform records.
- Exercise a full disposable filesystem and demonstrate recovery of unchanged encrypted wallet and chain database files. Record the exact fault and recovery scope.

## Wallet workspace acceptance

- The desktop, Android, and iOS presentation trees are independent of the previous clients. Use the same wallet envelope and pinned node invitation format.
- Start existing wallets locked. Verify both opening an existing envelope and restoring a backup without changing the original. Changing wallets or networks clears the session and payment review. Account for amount and fee in integer grains.
- Cover desktop layout at its minimum width and a regular width in both themes. Verify payment and pairing QR paths, failure messages, and lock behavior. Run Android lint, native package checks, and an isolated device or simulator smoke. Run an Xcode simulator build.
- Change the standard launcher for a platform after its native compatibility and startup checks pass. Keep open items and the paths to candidate packages in the validation report.
