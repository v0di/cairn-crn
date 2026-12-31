# Cairn (CRN)

Cairn is a proof-of-work payment network with a 37 million CRN issuance cap and a five-minute Mainnet block target. It uses ML-DSA-87 for transaction and connection signatures, ML-KEM-1024 in its TLS key exchange, and memory-hard Argon2d mining. The CLI and the Windows, Android and iOS wallet clients share the same Rust core. [Build and installation](BUILD.md) · [Ledger protocol](PROTOCOL.md) · [Connections](CONNECTION.md) · [Security boundaries](THREAT_MODEL.md) · [Validation](VALIDATION_REPORT.md)

**Cairn 0.10.0** starts separate chains on Mainnet, Testnet and Regtest. Use fresh node directories and wallets. Blocks hold up to 2 MiB and 256 inputs in total. One transaction can use all 256 inputs. The wallet supports multiple recipients in one transaction, with a fixed CRN amount per recipient and one fee for the batch. The 128-output limit includes change. Miner remembers authenticated providers across restarts while discovery is enabled. See the [cutover details](STATUS.md).

The source includes independent Node, Wallet and Miner commands with opt-in public service roles. The [independent services guide](docs/INDEPENDENT_SERVICES.md) has a Regtest walkthrough, protocol details and the current client cutover status.

From the Cairn repository, with the pinned Rust toolchain available, run:

```sh
cargo build --locked --release
cargo test --locked --release --all-targets --all-features
cargo run --locked --release -- --help
```

Use a separate directory for the local chain. The following sessions use the executable in `target/release/`. Use `cairn.exe` on Windows.

```text
cairn init local.redb
cairn create-wallet alice.cpw
cairn create-wallet bob.cpw
cairn backup-wallet alice.cpw alice-backup.cpw
cairn restore-wallet alice-backup.cpw alice-restored.cpw
cairn address alice-restored.cpw
cairn mine local.redb ALICE_ADDRESS
cairn mine local.redb ALICE_ADDRESS
cairn mine local.redb ALICE_ADDRESS
cairn sign local.redb alice.cpw BOB_ADDRESS 100000000 1000 payment.tx
cairn mine local.redb ALICE_ADDRESS payment.tx
cairn balance local.redb BOB_ADDRESS
cairn verify local.redb
```

Wallet actions prompt for passwords on the console. `create-wallet` prints a public receiving address, and `address` verifies the wallet before deriving it. `sign` prints the recipient, payment, fee and total in grains and requires the user to type `SIGN`. `mine` fully validates the transaction and proof before persisting a block. One CRN represents 100,000,000 grains.

Backup and restore publish the verified encrypted envelope using an atomic non-overwriting hard link. Use a trusted, user-owned directory on a filesystem that supports hard links and restricts access to the wallet's owner. Unix creation uses mode 0600 and synchronizes the parent directory. Windows inherits the destination directory ACL. Use `cairn change-password alice.cpw` to replace the password while preserving the wallet address and keys. Existing backups keep their original password. The current `.cpw` wallet envelope and `CRNDB002` archive require the current Cairn binaries.

## Connect to a local node by address

Create a disposable Regtest node. Keep its `.idn` file in an owner-controlled directory.

```text
cairn-node --network regtest init node.redb
cairn-node --network regtest create-identity node.idn
cairn-node --network regtest serve node.redb 127.0.0.1:39701 node.idn --open-peers --public-wallet --public-mining
```

In another terminal, connect by address. Confirm the first-use trust prompt after checking the endpoint. The balance example uses single-node filter trust for this isolated setup. Supply the receiving address created earlier for `ALICE_ADDRESS`.

```text
cairn-miner --network regtest --node 127.0.0.1:39701 --reward ALICE_ADDRESS --once
cairn-wallet --network regtest --node 127.0.0.1:39701 --trust-configured-node balance alice.cpw
```

Stop the serving node with Ctrl+C. Use a fresh database with a separate identity and port for another node. Pass `--peer 127.0.0.1:39701` to it. See [address connections](docs/IP_CONNECTIONS.md) for first-use trust, identity changes, and existing profiles.

## Recover an interrupted archive

Stop the node that owns the source archive. If an ordinary `verify` reports that the database requires recovery, create a separate checked copy. Keep the source until the replacement has reopened and shown the expected chain tip.

```text
cairn recover-db node.redb recovered.redb
cairn verify recovered.redb
```

The recovery tool refuses existing destinations, incompatible archive identities and invalid replay results. To verify the original live chain after a change, stop its node cleanly before using `verify`.

## Reproduce measurements

```sh
cargo run --locked --release --features bench-profile --example profile
cargo run --locked --release --example replay -- disposable.redb 64
```

The profile tool measures 36 Argon2d combinations with nine attempts each. The replay tool mines coinbase-only development blocks and checks replayed tip agreement. `tools/check-cairn-tls.ps1` tests the Cairn listener with an independent OpenSSL client and rejects classical-only negotiation. It accepts the compiled `network` integration test executable, a compatible OpenSSL executable and a fresh scratch directory. `tools/check-hybrid-tls.ps1` separately tests native OpenSSL ML-DSA certificate authentication in a disposable loopback session.
