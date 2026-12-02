# Rust design decisions

## Exact issuance pre-launch reset

- Preserve 50 CRN initial compensation and five-minute Mainnet and Testnet targets. A cumulative budget that halves the remaining issuance and apportions indivisible grains deterministically reaches 37 million CRN without an upward reward step. The independent model covers every positive reward. [Economic study](docs/ISSUANCE_37M.md)
- Bind the replacement schedule to new identities on all three networks. Domains for signatures, addresses, wallet envelopes, storage and peer handshakes apply to the new chains without changing encoding. Preserve prior local distributions and data as an explicit rollback path. [Network reset](docs/NETWORK_RESET_37M.md)

- Use redb with durable commits and a small explicit page cache. Persist the selected UTXO and transaction indexes and branch deltas. Full bodies are separate from metadata and do not require resident memory.
- Keep the version 1 scrypt and AES-256-GCM wallet envelope. Generate seeds locally with OS randomness, keep signing outside the node, and atomically write an encrypted envelope without replacing an existing backup.
- The new database does not open a live legacy database. Import canonical block exports into a new profile, or independently sync from genesis. Keep protocol identity separate from storage version.
- Format 2 commits address history and its undo atomically with chain selection. Importing canonical archives into a new profile avoids rewriting the operator’s source database.
- The phone uses a separate, opt-in TLS 1.3 listener. The scanned invitation transfers its application-scoped trust and a single enrollment code. The wallet works with user-owned, explicitly configured IPs or hostnames. Native Java and SwiftUI shells handle platform views, camera and file pickers. Rust implements pairing, ledger queries, encrypted storage, payment construction, proof validation and signing for both.
- The Linux CLI release uses static musl. An ELF program-header check enforces the absence of a dynamic interpreter and shared-library requirements. This supports an unpack-and-run CLI without installing a Rust toolchain. Linux desktop packaging is a separate target with graphics and windowing dependencies.

## Desktop interface refresh

The native Rust wallet uses the original Cairn purple palette and stone drawing. Native drawing keeps the artwork and icons sharp across window scaling without a web engine. Bundled Source Sans 3 provides stable typography. Receive separates the public address QR from the private, expiring phone pairing invitation. Mining presents the active wallet's reward address and a bounded block count before starting the existing miner.

Native path selection runs on the desktop worker to keep the wallet responsive while the dialog is open. Picked paths retain their operating system representation. The editable wallet and node fields also accept typed paths. Save and restore dialogs feed the existing encrypted wallet operations.

Action notifications overlay the bottom of the content and fade without moving the page. Success messages expire in five seconds, informational messages in eight, and errors in twelve. A new action replaces the previous notification. Node connection feedback depends on a successful authenticated status response. Wallet unlocking can succeed without a running node. Backup restoration reports success only after the encrypted file has been restored.

The desktop starts locked. Unlocking authenticates the encrypted wallet with its password, then retains the verified public address for the session. The signing key and password are discarded after unlock. Signing still authenticates with the password again. Network changes, wallet selection, and Lock wallet clear wallet data in the view. The versioned per-network saved list stores at most 24 native paths under the app data directory, with a lock and atomic replacement for updates. The list contains no wallet keys, passwords, or addresses.

## Android wallet storage

The Android app sandbox prohibits hard links. Pairing credentials are staged with restrictive permissions, synced and atomically renamed over the previous credential. Wallet creation and restore use an atomic no-replace rename on Android, through the safe file API in Rustix 1.1.6. The operation fails if the destination already exists. The filesystem is synced after publication. The stored formats remain compatible with existing wallets. [Android SELinux rules](https://android.googlesource.com/platform/system/sepolicy/+/e6945d00463ba1c55b4cfd560757b28536f6fba1/private/app_neverallows.te#92) [Android syscall list](https://android.googlesource.com/platform/bionic/+/refs/heads/main/libc/SYSCALLS.TXT#175) [Rustix advisory](https://rustsec.org/advisories/RUSTSEC-2026-0486.html)

## Desktop mining

The previous ten-block limit was a desktop picker bound. The desktop now matches the CLI limit of 100 blocks per job and checks for a stop request between bounded batches. SHA-256, network targets, template checks and reward rules follow protocol 1. The wgpu worker reuses fixed-size buffers, validates a known header on setup and verifies a reported nonce with the CPU. The ordinary node submission path still validates the block. [SHA-256 standard](https://csrc.nist.gov/pubs/fips/180-4/upd1/final) [wgpu device API](https://docs.rs/wgpu/30.0.2/wgpu/struct.Device.html)

## Wallet appearance and authentication in version 0.3.8

The source artwork is branding/mountain.svg. tools/render-brand.ps1 produces native launcher and in-app assets, including dark-mode artwork. A shared palette distinguishes available funds, warnings and errors. Wide desktop headers and compact phone tabs use separate layouts. Financial cards keep balance amounts and CRN together where platform layout permits and adapt the amount size.

The mobile Rust bridge starts locked. It verifies the encrypted wallet password on unlock and drops the decrypted key after authentication. The mobile user must still authorize payments with the password. Locking clears any pending transfer approval and hides wallet addresses, balance and history. Connection settings remain available so a locked wallet can pair or disconnect. The animation reports a completed lock or successful unlock.

## Blue banking interface in version 0.3.9

Blue identifies navigation and primary actions. Green, yellow and red keep their status meanings. Wide Windows layouts have a separate right-hand navigation panel and place the balance and funds statement together. Phone navigation uses Overview, Payments and Settings, with Send, Receive and Activity grouped in Payments. The mark uses one horizontal base with the blue trail inset above it.

The lock feedback stages key insertion, rotation, and withdrawal over 560 ms with a separate hinged motion for the shackle. The status text stays fixed and reflects the wallet session immediately.

## Wallet home in version 0.4.0

The apps use a banking home with an account summary and large shortcuts. Each action opens a detail screen with a Home control. Desktop widens the shortcut grid when space permits, and mobile keeps two columns. Cairn branding uses blue with a peach highlight on the Send shortcut. The network picker stays square. Itaú's app guide describes the one-touch access pattern that informed the navigation. [Itaú app guide](https://www.itau.com.br/app-itau)

## Navigation and appearance in version 0.4.1

The desktop lists wallet sections in a left sidebar and keeps the account overview in the main area. Mobile presents a bottom Shortcuts button with Wallet overview and everyday wallet actions. The wallet card theme now follows the app appearance in each native UI. The light palette uses a pale-blue card with dark text, and the dark palette uses deep blue with light text. [Itaú app guide](https://www.itau.com.br/app-itau)
# Wallet workspace decisions

- Keep the presentation sources in new native packages. Reuse consensus, encrypted envelopes, input validation, signing, and node trust through the existing Rust interfaces.
- Maintain a separate versioned per-network workspace index. Read the old encrypted file in place, register external desktop files without moving them, and allow users to choose when to export or restore a backup.
- Keep payments and node selection outside the view layer. Require the password at signing, hold a single review, and store the transaction intent and a submission marker before contacting the node. Uncertain results can be checked and retried with the same transaction.
- Date history using the active block header timestamp when supplied by the node. Older nodes show block height. Show real confirmation data from the current chain and use the transaction ID when the input and output addresses are unavailable.
- Stage legacy and workspace binaries side by side during validation. The iOS archive is source, and the Android debug APK is only suitable for matching development signing.

## Wallet 0.6.5 node lifecycle

Desktop wallet connections use local profiles. The desk app can still issue an authenticated Android pairing invitation through the selected local node. Creating a node requires an empty folder and gives it an explicit network. The desktop launch settings live in a versioned local JSON file beside the chain database. Imported profiles can be started with reviewed settings. Removal drops the wallet's saved entry. The profile's chain data is retained.

Shutdown goes through the authenticated local endpoint and waits for the exclusive storage lease. The wallet keeps the lease while it removes the saved entry from its workspace. A timeout leaves the entry available for inspection and retry. Mining retries with a fresh template after a bounded nonce batch or a competing tip and stays cancellable between batches.

## Independent local profiles and wallet network selection

The desktop aggregates the per-network indexes into a single saved-node list. Registration derives the profile network from verified local metadata and works when a profile is stopped. Launch uses the profile's own directory, network, and listener settings. Selecting a node verifies it in its network workspace before switching the wallet context. A failed selection preserves the current connection and network. A successful switch clears network-specific wallet data and pending payment reviews. Settings retains a wallet network picker for offline use.

## GPU process and offline wallet data

The desktop wallet runs WGPU adapter discovery, startup vectors and scans in a child process. On Windows the instance enables Direct3D 12 only. Windows recorded two previous Cairn crashes in Intel's Vulkan driver. macOS and Linux use Metal and Vulkan respectively. The miner sends bounded requests over redirected pipes. Only adapter information, a block header and a hash count cross that interface. The wallet process holds all node settings and credentials, and verifies returned nonces in software. A watchdog bounds startup and scan waits. Closing or canceling the mining job stops the child. System-wide display driver failure is outside the child process boundary.

Offline wallet views are optional versioned AES-256-GCM snapshots with a fresh OS-generated nonce for each write. The cache key derives from the authenticated wallet seed under its own hash domain and includes the network ID. The key remains in zeroizing memory while the wallet is unlocked. The snapshot contains balances, first-page activity and the time saved. It uses a bounded private file and an atomic replacement. Payments still request current data and transactions from the selected node. Corruption or any snapshot I/O failure can discard the cached view while preserving normal wallet and chain operation.
