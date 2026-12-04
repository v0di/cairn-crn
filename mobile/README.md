# Cairn wallet on Android and iOS

Both mobile clients use the same Rust wallet and node protocol as the desktop package. They keep their platform-specific presentation and camera integrations. For native builds see [Build Cairn](../BUILD.md).

1. Select the intended network and make or restore a wallet using an encrypted backup created by this protocol.
2. Open Network and choose **Connect to wallet endpoint**. Create or unlock the separate wallet connection identity and copy the displayed public identity.
3. Give the public identity to your operator. The operator configures the running node to admit it through its wallet service, for example with `cairn serve … --allow-wallet WALLET_ID`.
4. Obtain the operator’s verified identity fingerprint and reachable endpoint. Enter them manually or scan a connection QR and review the decoded values, including the network. Choose **Connect** to verify the authenticated connection before saving it.

One TCP listener serves peers and wallet clients. Wallet admission is independent of peer admission. The endpoint is an IPv4 address or a bracketed IPv6 address and a port. Its listener must be reachable through the selected LAN, VPN or other operator-configured route. The certificate presented during the TLS handshake is temporary. Trust uses the separately verified node fingerprint and application proof.

An external node can see public wallet queries, supply stale chain information, or withhold transactions. Spending authorization and recovery data remain on the wallet device. See [connection protocol](../CONNECTION.md) and [threat model](../THREAT_MODEL.md).
