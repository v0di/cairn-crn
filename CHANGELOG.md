# Changelog

## 0.10.0

- New genesis blocks and network IDs isolate all three chains from 0.9.x. Blocks now hold up to 2 MiB and 256 spending inputs. A single transaction can use up to 256 inputs and 128 outputs.
- Send to distinct recipients in one transaction with a fixed amount for each. Review every address, the fee and total before signing. Maximum remains available for single recipients.
- Mining remembers authenticated, synchronized fallback providers by network. Forget a fallback in Connections or disable discovery to clear them.

## 0.9.22

- Wallet Network shows the saved address, network, access mode and connection state. Live height belongs to the connected endpoint, including when a backup is in use. Sync details retain the exact verified and scanned heights.
- Wallet shows remaining verification and scanning work when the heights agree. The payment review and signing screens show the recipient and the exact debit. An uncertain payment offers a retry of the same transaction.
- Node shows catch-up progress based on peer reports. Estimates are informational. Chain validation and selection remain independent.
- Miner puts the live hash rate next to its graph and shows block fees and rewards in CRN. Automatic stop conditions stay in Mining.
- Node and Miner remember dashboard refresh and close confirmation preferences.

## 0.9.21

- **Use maximum** shows the exact sendable CRN after the selected fee. Review shows the final amount and fee before authorization.
- New wallet and connection passwords require 12–1,024 bytes. Existing encrypted wallets and backups retain their original passwords.
- Pending activity prioritizes recent payments. The wallet retains local pending transfers outside the node's first page, even if an old input amount is unavailable.
- Wallet discovery reports directory limits and keeps the active wallet visible. Failed registrations explain when the encrypted file was saved. Android deletion rollback uses a non-overwriting rename.
- CPU mining refreshes jobs for improved payment offers, including when the current job already contains transactions.

## 0.9.20

- Wallet shows the sender in payment details, distinguishes multiple signers, and uses local transaction times. Save, rename and select recipient addresses per network from Send.
- A cold, locked wallet with an encrypted checkpoint now explains how to resume instead of showing a fresh foreground scan from zero. Explicit background scans remain available.
- Android uses compact wallet rows with a management menu and a single block height.
- Node keeps setup in the current view, with a profile selector and a start control in Network. Public wallet sync hides empty authorization lists and folds existing private permissions into a separate control.
- Miner prioritizes candidate details and recent activity, with hardware readings available on demand.

## 0.9.19

- Node combines setup and service permissions under Network. The header identifies the selected profile.
- Miner shows session, process and hardware readings together. Connections now contains the network selector. Settings saves optional time, block, power and supported thermal limits.
- Miner Activity records the accepted block's transactions, reward, fees, size, timestamp and nonce.
- Wallet transaction details show the block height or Unconfirmed on desktop, Android and iOS.

## 0.9.18

- Android updates the open synchronization dialog and offers a visible, stoppable continuous locked scan alongside scheduled background checks.
- Wallet downloads compact filters during header proof verification on a direct chain extension. Filter agreement and block verification still apply before balances change.

## 0.9.17

- Include pending payments and their fees in standalone Miner candidates. Refresh empty jobs when new payments arrive and show the included totals in the desktop inspector.
- Send another payment using separate confirmed funds while earlier payments await confirmation. Check individual payments in Activity and retry the original signed transaction if its status is unknown.
- Show times on pending receipts and sends, keep reservations across restarts and migrate the previous single pending record on first access.
- Scan up to 48 blocks per catch-up round. Reuse agreed filters for a background wallet in the same refresh and retain the second desktop proof verifier only during catch-up.
- Show transient feedback at the bottom of Wallet, Node and Miner. Keep ongoing sync and connection information visible.

## 0.9.16

- Android and iOS schedule locked wallet scans for Public and Trusted connections. **Background sync** defaults to on under Settings → Synchronization.
- Enable **Transaction notifications** there for a generic alert when a new payment confirms. The alert contains no amount, address, wallet name or transaction ID.
- Mobile operating systems control background timing. Authorized connections require an unlocked wallet for payment updates.

## 0.9.15

- Manage private wallet connections in Node → Network → Authorized wallets. Each node remembers its own list across restarts.
- Revoking an identity closes its private sessions immediately and prevents new ones. Public wallet sync remains a separate operator setting.

## 0.9.14

- Enable **Sync all saved wallets** by default in Wallet settings. Public and Trusted connections scan known wallets on the current network while the app is open.
- Reuse verified headers and keep separate wallet scans in memory. Switching wallets still requires authentication and a current node check.
- Speed up desktop header verification, retain the latest verified checkpoint on clean exit, and allow bounded WalletSync request bursts.

## 0.9.13

- Restore **Retry same transaction** when reopening an unresolved payment in the desktop Wallet. The wallet retries the original signed payment by transaction ID.
- Check payment status while background wallet synchronization runs. Keep the result tied to the selected wallet and transaction.
- Show a dash in the date column for unconfirmed desktop Activity rows without a timestamp.

## 0.9.12

- Keep wallet verification and scanning on the branch available from connected nodes when an encrypted checkpoint contains previously verified work. Remain read-only until a source serves the winning verified chain.
- Reuse healthy WalletSync sessions during discovery, wait for changes on the active source, and scan larger bounded batches during background catch-up.
- Prefer responsive mining providers reporting the independently verified tip. Try another provider when a template is unavailable or invalid.
- Count each authenticated node identity once in the Node app, including when both inbound and outbound sessions are open.

## 0.9.11

- Enable Miner and public Wallet discovery by default. Nodes share signed mining and wallet services over the same scoped network paths used for P2P discovery.
- Keep usable signed referrals during the connection session so Miner and Wallet can continue through a bootstrap outage. Preserve configured identity pins and provide an opt-out.
- Identify the network of an entered Miner endpoint and save it under the verified network after review.

## 0.9.10

- Discover reachable peers automatically through shared local and overlay-network bootstrap connections. Exchange signed endpoints before chain catch-up and keep scoped addresses out of public peer inventories.
- Cancel outgoing peer I/O when stopping a node so shutdown can interrupt an in-flight discovery request.
- Show the connected node’s chain height separately from the wallet’s verified height. A rebuilt node on an earlier verified block shows a catch-up warning and payments remain paused until a usable source serves the verified tip.

## 0.9.9

- Continue checking headers and scanning confirmed activity for known wallets on Public and Trusted connections while the app is open and the wallet is locked.
- Fetch up to eight compact filters together without changing the wallet’s filter agreement or matched-block checks. Older nodes continue to serve one filter at a time.

## 0.9.8

- Update registered Windows installations in place and keep selected apps, shortcuts, wallets, and node data. Setup can repair an interrupted upgrade.
- Distinguish Wallet, Node, and Miner by their Wallet, Network, and CPU Phosphor badges. The Android and iOS Wallet icons use the Wallet badge.
- Enable authenticated public peers, wallet sync, and mining when creating a node in the desktop app. The default listener is loopback and saved profiles retain their own settings.

## 0.9.7

- Configure opt-in pruned storage for new Node profiles in the desktop app or CLI. Adjust the retained block budget when restarting an existing pruned node.
- Keep full validation and reorganization data while discarding old block bodies. Inspect retained storage, recover a copy, and compact a stopped pruned database through the CLI.
- Explain when a wallet scan needs an archival peer, and use a verified archival source for historical bodies when available.
- Automatically use eligible saved wallet endpoints when the preferred node goes offline or cannot serve the required synchronization data.

## 0.9.6

- Resume desktop and command-line mining from the latest locally saved verified headers. Recheck the connected node's active chain before requesting a template.
- Keep desktop Miner connections and the selected network across app restarts. Remember the exact node identity accepted when adding each connection.
- Rebuild a damaged mining checkpoint from genesis and save the winning branch after a reorganization.

## 0.9.5

- Show the miner's verified height and the node's reported height during chain checks. The header also shows when the miner requests a work template.
- Show wallet filter synchronization in the Windows and Android headers. Wallet sync details retain the scanned and verified heights.
- Use the standard dimmed unlock backdrop on desktop. The custom OpenGL framebuffer callback has been removed.

## 0.9.4

- Resume wallet scans from an encrypted local checkpoint when reopening. Rewind confirmed history and balances to the common block after a reorganization. Rebuild the scan when its checkpoint cannot be used.

## 0.9.3

- Show node details and live traffic in compact cards, with two columns when the window has room.
- Begin scanning blocks from verified headers while later headers are still being checked. The live wallet view and payment preparation wait for the winning tip to be fully verified and scanned.

## 0.9.2

- See each Node profile's listen and advertised endpoints, validated height, peer sessions, pending transactions, and directional network rates on its card.
- Reopen the Node app with previously started profiles available as stopped entries. Restart still requires the node identity password.
- Retain the last successful Node and Miner readings through routine chain updates. Show longer interruptions without clearing the measurements or shifting controls.
- Show the encrypted last-known wallet balance after unlock and resume verification from locally authenticated headers where available.

## 0.9.1

- Continue verifying wallet history in bounded background batches during catch-up.
- Reuse authenticated WalletSync connections and wake on node changes to the chain or mempool.
- Show observed pending transfers separately from confirmed funds. One configured node supplies observations in Trusted node mode. Public mode waits for two distinct node identities to agree.
- Keep confirmed wallet synchronization compatible with 0.9.0 nodes. Live pending activity requires updated nodes.
- Choose which Windows apps and command-line tools to install, and which shortcuts to create. Interactive Setup can install the latest stable GitHub release automatically after verifying its download.

## Production engineering audit

- Coordinate bounded block requests across peer sessions and keep transport alive when an individual block download stalls.
- Expose synchronization evidence in the CLI, Windows wallet, Android wallet and iOS source.
- Update Android connection and balance widgets in place during background refresh.
- Validate external wallet history structure and exact signed grain amounts before rendering.
- Carry Linux dependency findings into the release archive and evaluate the scoped RustSec match against an explicitly selected unaffected backend.
