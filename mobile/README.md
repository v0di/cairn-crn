# Cairn wallet on Android and iOS

Both mobile clients use the same Rust wallet and node protocol as the desktop package. They keep their platform-specific presentation and camera integrations. For native builds see [Build Cairn](../BUILD.md).

1. Select the intended network and make or restore a wallet using an encrypted backup created by this protocol.
2. Open Network and choose **Connect to wallet endpoint**. Create or unlock the separate wallet connection identity and copy the displayed public identity.
3. Give the public identity to your operator. The operator configures the running node to admit it through its wallet service, for example with `cairn serve … --allow-wallet WALLET_ID`.
4. Obtain the operator’s verified identity fingerprint and reachable endpoint. Enter them manually or scan a connection QR and review the decoded values, including the network. Choose **Connect** to verify the authenticated connection before saving it.

One TCP listener serves peers and wallet clients. Wallet admission is independent of peer admission. The endpoint is an IPv4 address or a bracketed IPv6 address and a port. Its listener must be reachable through the selected LAN, VPN or other operator-configured route. The certificate presented during the TLS handshake is temporary. Trust uses the separately verified node fingerprint and application proof.

An external node can see public wallet queries, supply stale chain information, or withhold transactions. Spending authorization and recovery data remain on the wallet device. See [connection protocol](../CONNECTION.md) and [threat model](../THREAT_MODEL.md).

## Background synchronization and transaction alerts

Open **Settings → Synchronization**. **Background sync** defaults to on. Public and Trusted connections can scan known receiving addresses when the app is locked. **Sync all saved wallets** controls whether the scan includes the other known wallets on the selected network. Authorized connections require the selected wallet to be unlocked for wallet-specific requests.

Android checks once when the activity stops and registers a network-dependent periodic job with a 15-minute interval. iOS requests an app refresh with an earliest start 15 minutes later. Each scheduled run checks up to eight batches and stops between batches when its time budget is exhausted. Normal node timeouts still apply to a batch in progress. Battery policies, network availability, force-stopping the app and background restrictions can delay or prevent execution. Opening the app resumes foreground checks.

Enable **Transaction notifications** and grant system permission to receive local, generic alerts for newly confirmed payments. The first complete scan establishes a baseline. The wallet tracks the highest observed height in memory for each scanned identity, ignores mining rewards and groups new payments in one alert per scan. An authorized connection uses the unlocked wallet’s latest activity page. Replaying previously observed heights, switching sources, or reestablishing the baseline after process termination can suppress an alert. Check Activity for the authoritative payment state.

The scheduled operation requires a locked workspace and returns only eligibility, connectivity, catch-up and notification flags. It uses the same verification and peer requirements as foreground scanning. No password, spending key, address, amount or transaction ID is sent to a notification service. There is no push server. The application keeps locked scan progress in memory and writes encrypted checkpoints only with an unlocked wallet.

To verify on a device, enable notifications on a disposable Regtest wallet, finish its first scan, background Cairn and confirm a payment from a second wallet. On Android, exercise JobScheduler job 731 with the test package. On iOS, test the app refresh on a device with Background App Refresh enabled. Check for a single generic alert, then reopen the wallet, verify that it is locked and unlock to check Activity. Repeat with permission denied, background sync disabled, a disconnected node, a wallet switch and an Authorized connection.
