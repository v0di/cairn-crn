# Protocol cutover and release gates

Cairn uses a separate chain identity, genesis, spending scheme, network transport, and database format from the previous development implementation. Running a legacy executable against these files is unsupported. Disconnect or stop legacy test nodes before starting operators on the replacement protocol. Keep old development data separate and use new profiles and wallets for Mainnet, Testnet and Regtest.

| Item | Scope |
|---|---|
| Supply and timing | Exact authorized cap is 37 million CRN. Mainnet and Testnet target five minutes. |
| Chain archive | Version 2 remains archival. Version 3 provides opt-in block pruning with the same block validation and undo rules. See [storage](../STORAGE.md). |
| Mining | The built-in miner runs the specified memory-hard proof on CPU. The earlier GPU worker computed a different proof. |
| Wallet files | The current encrypted envelope is compatible with the earlier isolated implementation of this protocol. Legacy spending keys do not transfer across formats or chains. |
| Remote wallets | Both ends authenticate pinned identities. The node operator must authorize the wallet client's separate connection identity. |
| Node endpoints | Current connection codes carry numeric IP endpoints. Invitations contain public identity information. |
| Platform signing | Signed store and installer publication requires release signing inputs. Chain consensus and wallet transport never trust platform release signers. |
| Update policy | The CLI verifies manifests and persists the highest accepted sequence against an explicitly provisioned root and platform. Root rotation and store integration require separate procedures. |

See the [validation report](../VALIDATION_REPORT.md) before promoting any artifacts.
