# Connect a Cairn wallet to a node

The desktop, Android and iOS clients share the same authenticated wallet connection. A running node has one TCP address for peer and wallet requests, with separate authorization for each service.

- In the wallet, choose the network and create or unlock a **connection identity**. Send its public identifier to your node operator.
- The operator sets `--allow-wallet WALLET_ID` when starting a node. A local node started from desktop Cairn can also be configured with the wallet's public identity.
- Obtain the node's address and verified identity fingerprint over a trusted route. Enter these values in **Connect to wallet endpoint**. The mobile app can populate the same fields from a connection QR before confirmation.

For an address outside your LAN, the node must advertise a reachable numeric IPv4 or IPv6 endpoint. The fingerprint stays independent of the address and verifies possession of the node key. Read [the connection protocol](CONNECTION.md) for authorization, peer discovery and TLS details.
