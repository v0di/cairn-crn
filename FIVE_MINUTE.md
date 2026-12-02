# Five-minute Cairn network transition

This document records the previous 21-million-era networks. The current candidate uses [fresh 37 million CRN network identities](docs/NETWORK_RESET_37M.md).

Mainnet and Testnet select new network identities beginning with this release. They target 300 seconds with their existing two-day ASERT half-life. Regtest retains 10 seconds, its existing genesis, and its 60-second half-life.

| Parameter | Mainnet | Testnet | Regtest |
| --- | --- | --- | --- |
| Numeric network ID | 4 | 5 | 3 |
| Address prefix | crn5 | tcrn5 | rcrn |
| Node P2P / RPC defaults | 49371 / 49372 | 59371 / 59372 | 39371 / 39372 |
| Storage namespace | mainnet-5m | testnet-5m | regtest |
| Genesis time, Unix seconds | 1795478400 | 1795478400 | 1794614400 |
| Genesis nonce | 50672 | 133 | 21 |
| Genesis block ID | 00003ee44d5647d42587e5dca56a6c2da51656c6d019b8c2b6047203c92d5cff | 00909da5c90a06a5e672d3caf90bcdffee6b26baf949fdeb25841e3d27389f5b | 09658fb01b4949f8a2c6e799689fc683efaebc3610691a4fd6d8d54648b47b95 |

P2P peers must agree on numeric network ID and genesis. Signed transactions and wallet envelopes bind numeric network ID. Invitation payloads bind the storage namespace and the gateway handshake binds the numeric ID. Regtest invitations keep their original namespace. In ASERT, the genesis timestamp comes from the selected chain parameters. The transaction and block encoding version stays at 1. For new Mainnet and Testnet, the new rules apply from genesis. No balances, history, or saved node selections carry forward on the replacement chains. The existing data remains readable with 0.6.9 Desktop and 0.6.8 Android tooling. Export encrypted backups for legacy wallets before installing if you need access to old balances. CLI default profiles retain the `var/rust2-` prefix and append the storage namespace.

## Verification gates

- Verify independently derived genesis commitments, scheduled timing, integer ASERT adjustment, and network separation. Run replay, fork choice, wallet, and system integration suites.
- Run continuous miner lifecycle and concurrent cancellation tests, GPU vectors, and the full app suites. Record sanitizer availability and the actual coverage.
- Verify packaged hashes, execute installer smoke tests in isolation, and install on an authorized Android device if available.
