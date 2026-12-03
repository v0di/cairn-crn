# 37 million CRN pre-launch network reset

The candidate starts three independent chains without importing balances, blocks, or mempools from the preceding release. There is no height-based change on an old chain. An old program presented with the replacement chain will reject its different identity.

| Parameter | Mainnet | Testnet | Regtest |
| --- | --- | --- | --- |
| Network ID | 6 | 7 | 8 |
| Address prefix | crn37 | tcrn37 | rcrn37 |
| Storage namespace | mainnet-37m | testnet-37m | regtest-37m |
| Default P2P / RPC ports | 49371 / 49372 | 59371 / 59372 | 39371 / 39372 |
| Target interval (seconds) | 300 | 300 | 10 |
| ASERT half-life (seconds) | 172800 | 172800 | 60 |
| Genesis Unix time (seconds) | 1795478400 | 1795478400 | 1794614400 |
| Genesis nonce | 314230 | 58 | 41 |
| Genesis ID | 000029f94f31c35473f1723653db942e80a7e3d3014d24057bd9d7cecd568892 | 0073ff32d0e75056f37c574a3d096e05726003ff069c383a1a97a6510495d072 | 0351f11ba90440e4089662147f5e62a4a2d86d6297a1a1deb748809add9a941b |

The genesis vectors were generated independently with Node's SHA-256 implementation from the protocol's byte layout. The calculation recomputed all three preceding commitments before searching each replacement nonce from zero. The Rust conformance tests verify the commitments, exact decoded headers, and bounded nonce search. The genesis timestamps remain deterministic anchors. Time elapsed since the anchor can affect early difficulty. Disk metadata binds network ID and validates its genesis. Wallet envelopes bind network ID, transaction signatures commit the network field, P2P peers check ID and genesis, and wallet connection details bind the namespace and endpoint network.

## Local coexistence and rollback

The tested release starts fresh profiles under the new namespaces. Use a separate directory and distinct listener ports when running both releases on one computer. Upgrading a profile in place or exporting its blocks into a replacement database cannot convert it. An existing wallet file remains usable on its original chain with the original binaries and password. Create new wallets for the replacement chains. Wallet backups belong to the chain on which they were created.

Pre-change inventory identified five Cairn Rust processes and two preceding package directories on the Desktop. The replacement candidate uses disposable profiles and a separate package. The Desktop data was preserved. Reusing the previous distribution remains the rollback path for that local history. If an operator later chooses to retire it, stop the exact affected process, locate its data directory and matching wallet files, and verify encrypted backups with the preceding build before removing anything. Do not include these backups in a distributable archive.

The Windows reset rehearsal started one previous-release node and one current node on loopback for each named network. The current node recorded `handshake-network`, registered zero peers, and retained its own genesis. The old databases and wallets were still readable by the matching executable. Separately, the owner's Android application was replaced with a clean install by request after verifying the candidate APK.

See the [monetary policy study](ISSUANCE_37M.md), [protocol](../PROTOCOL.md), and [validation report](../VALIDATION_REPORT.md).
