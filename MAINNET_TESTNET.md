# Mainnet and testnet operator guide

This release implements both network identities and has been qualified on isolated actual-rule chains. Neither network is publicly launched, independently audited, or demonstrated to have independent operators/hashpower. No public seed service is supplied. Testnet CRN has no promised value; Regtest funds never move to another network.

## Build and select a network

Install the exact Node version in .node-version (26.13.1); verify its upstream distribution checksums. From the project directory:

```sh
npm ci --ignore-scripts
node tools/check.mjs
node --test test/*.test.mjs
node tools/run-config.mjs configs/testnet.json
```

Use configs/mainnet.json for Mainnet. The supplied profiles bind P2P to loopback and have no peers; a node with zero peers has no external chain view. They are safe operator starting points. A separate terminal can run:

```sh
node src/cli.mjs node status --network testnet --dir .cairn/testnet
node src/cli.mjs wallet create --network testnet --dir .cairn/testnet
node src/cli.mjs wallet address --network testnet --dir .cairn/testnet
node src/cli.mjs mine work --network testnet --dir .cairn/testnet --address YOUR_TESTNET_ADDRESS --count 1
node src/cli.mjs node shutdown --network testnet --dir .cairn/testnet
```

Passwords are prompted privately. Never supply one as an argument or send it to support. Mining here is an example for an operator's isolated test environment; this project execution launched no public miner. mine local and timestamp overrides are Regtest-only. mine work uses the network's real target and validates each submitted solution. Mining on a low-hashrate network does not demonstrate economic security.

Mainnet uses crn addresses, network1, P2P19371/RPC19372 and .cairn/mainnet. Testnet uses tcrn, network2, P2P29371/RPC29372 and .cairn/testnet. Regtest uses rcrn, network3, P2P39371/RPC39372 and .cairn/regtest. Exact genesis IDs and rules are in configs/ and PROTOCOL.md. Verify genesis with node src/cli.mjs genesis show --network testnet. Do not share wallets or data directories across networks.

For an independently operated P2P network, copy a profile, select the intended interface explicitly, and configure multiple real peers from independent operators in peers. Manual peers use literal canonical IP:port strings (IPv6 in brackets). Public discovery excludes reserved/private ranges. Private lab discovery requires explicit allowLocal:true or --allow-local. Bootstrap sources only introduce peers; all history and work are validated locally. Public listening/firewall/router changes are operator work and were not performed. P2P is unencrypted and exposes connection IPs; it is not an anonymity service.

## Wallet, desktop and phone

The desktop executable accepts --node-dir .cairn/testnet --profile var/testnet-desktop-profile; keep a distinct profile per network. It reads the local authenticated admin API. Mainnet/testnet do not use the managed Regtest Start Wallet launcher. Keep that existing personal setup separate.

The native phone app supports both networks, local encrypted key storage/signing and camera QR pairing. Run a separately managed HTTPS access gateway beside the selected running node. Use a certificate that the phone already trusts and that covers the intended hostname:

```sh
node apps/tools/build.mjs
node apps/server.mjs --dir .cairn/testnet --bind 127.0.0.1 --port 29491 --cert PRIVATE_TLS_CERT_FILE --key PRIVATE_TLS_KEY_FILE --advertise-host YOUR_CERTIFICATE_HOSTNAME
```

The gateway checks the advertised hostname against the certificate and puts it first in the pairing invitation. For actual LAN access, choose the exact LAN interface in --bind; configure access controls deliberately before running it. This example does not publish a service. --host adds an allowed HTTP Host; --advertise-host chooses the QR origin. Direct TLS is tested; reverse proxies/port rewriting are not qualified. Keep admin RPC on loopback. No public wallet gateway is approved by these local tests.

Open the desktop's Set up phone view, scan with phone Settings → Reconnect → Scan desktop QR, verify network/hostname and pair. The one-use code expires after ten minutes. Keep the QR/code private. If the gateway has a used/expired invitation, restart that independently managed gateway; the automatic managed helper remains Regtest-only. A generic Android release trusts system roots and contains no personal CA/IP. Do not install the author's private debug APK or a phone-wide development CA. The optional local Regtest debug build scopes its public CA to exact hosts inside that app only.

Create a fresh wallet for each network or import the matching encrypted .wallet backup and password privately. An existing Regtest backup cannot become a Testnet/Mainnet wallet. Back up and test restoration before relying on it. Browser-served wallet code inherits trust in its serving origin. Desktop/native releases also require a trustworthy build and signing/update process.

Transfers (amounts and fees are integer grains, 100000000 grains = 1 CRN):

```sh
node src/cli.mjs wallet balance --network testnet --dir .cairn/testnet
node src/cli.mjs tx transfer --network testnet --dir .cairn/testnet --address RECIPIENT_TESTNET_ADDRESS --amount 100000000 --fee 1000 --yes
node src/cli.mjs wallet history --network testnet --dir .cairn/testnet
node src/cli.mjs wallet backup --network testnet --dir .cairn/testnet --out PRIVATE_BACKUP.wallet
```

Coinbase maturity is100 blocks. Mainnet/testnet target interval is120 seconds, not a guaranteed arrival time. Confirmations are probabilistic; majority hashpower can reorganise or censor. The CLI verifies parent transaction commitments before signing and requires exact fee authorisation. A dishonest node can still lie about the best chain or availability; this is not a phone light-client proof of global consensus. Device reservations are local: concurrent sends from the same key on different devices can conflict. Do not blindly rebroadcast missing-input transactions; reconcile/status first.

## Capacity, monitoring and recovery

The defaults remain conservative experimental bounds:10000 total stored blocks including forks/genesis,256MiB raw blocks,100000 live UTXOs,200000 transaction IDs and512MiB main SQLite database. Body/undo caches hold at most128 entries and16/8MiB encoded bytes. Decoded object overhead is additional. Wallet history/proof queries still scan history and have time/page limits; large transaction-rich chains are not qualified. The5000-block measurements are empty-block local measurements, not Internet capacity claims.

Generate a canonical policy file before increasing measured capacity:

```sh
node tools/resource-policy.mjs --out var/operator-resources.json --max-blocks 20000 --max-bytes 536870912 --max-db-bytes 2147483648
node src/cli.mjs node start --network testnet --dir .cairn/testnet --resources var/operator-resources.json
```

This example is configurable headroom, not a tested20000-block claim. Other flags are --max-utxos, --max-txids, --cache-entries, --body-cache-bytes and --undo-cache-bytes. The file is strict canonical JSON with version1; use the generator rather than reformatting it. Limits are local policy, never consensus. Raise them only within available RAM/disk and benchmark independently. Status reports used counts, encoded cache bytes, RSS, database bytes and storageError. Reaching capacity stops admission with a temporary local error; it never invalidates a valid chain. Restart with suitable limits to continue. No pruning/trusted snapshot shortcuts exist.

Stop the node before offline chain verify, integrity, export or reindex. Format2 migration validates every stored block from genesis, derives/compares undo and compares stored UTXOs before marking the migration complete. Partial format1 migration resumes; missing/corrupt format2 undo fails closed. Back up validated block exports before upgrading. Older binaries reject format2; downgrade by importing validated exports into a fresh directory with a compatible binary, never by editing the format number. Reindex regenerates derived indexes/undo from valid block data, with transactional table replacement and headroom for temporary copies. It cannot repair lost or invalid block bytes. Recover those from a verified backup or untrusted peers with full validation in a fresh directory. Never delete the only wallet/backup or silently reset a chain after corruption.

## Public launch gates

Remaining gates include independent professional consensus/wallet/native/build review; long-duration Internet attack and transaction-rich capacity testing; Linux/macOS execution and iOS compilation/device QA; reproducible builds on independent hosts; trustworthy release signing/update distribution; independent full-node operators and miners; real bootstrap deployment and monitoring; incident response and backup drills. This implementation does not create those external facts.

The existing genesis identities are experimental and dated2026-11-14. Anyone with the source can mine private valid histories now. These qualification histories are disposable and are not a shared public ledger or founder allocation. A coordinated future launch must explicitly decide whether to adopt an established history or define a reviewed new network identity/genesis/specification; changing genesis under the existing identity would split consensus. Do not promise a fair launch, decentralisation, attack resistance or Mainnet readiness from these tests.
