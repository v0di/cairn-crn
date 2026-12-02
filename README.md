# Cairn

<img src="branding/mountain.svg" width="100" height="56" alt="Cairn mountain logo">

Cairn is a SHA-256 Proof-of-Work payment network. The Rust implementation includes a full node, CLI wallet, miner, disk-backed UTXO validation and native desktop and phone wallets. It uses the existing protocol 1 genesis identities, addresses, transaction encodings and encrypted wallet backup format.

## Build

```sh
cargo build --release --locked
cargo build --release --locked --manifest-path wallet-ui/desktop/Cargo.toml
```

Use the Rust version in `rust-toolchain.toml`. In the Wallet 0.8.3 package, open `Windows/cairn-wallet-desktop.exe`. `Windows/cairn-rust.exe` provides the node, CLI wallet, and miner. On Windows the wallet uses the existing workspace. Mainnet and Testnet open the separate five-minute network namespaces. Node administration uses a separate authenticated loopback service. [Wallet builds and packaging](wallet-ui/README.md)

Use **Wallets** to create, open, restore, or back up a wallet. The header opens the wallet picker and lock controls. **Overview** shows available, confirmed, pending, immature and reserved amounts beside the payment actions. Select an **Activity** entry for transaction details. **Settings** offers System, Light, and Dark appearances and an auto-lock delay. The initial delay is five minutes of inactivity.

In **Network → Connect to a local node**, create a node in a folder you choose, or use **Open local profile** to save a running or stopped node. Saved nodes show their network, state, and database size. Click a card for details or use **Rename** to change its saved name. Starting a node leaves the wallet network and selection alone. **Use this node** connects to a running node and opens the wallet context for its chain. **Settings → Wallet network** switches the wallet when no node is running. **Stop** and **Remove** wait for the node to release the database. Removing a saved node preserves its data folder. A running node can show its wallet address and certificate fingerprint under **Wallet connection details**. [Node setup and mobile connection](wallet-ui/README.md)

The **Mining** page shows node readiness and gives you CPU or GPU selection, reward address, job size, hash rate, progress, and cancellation. GPU work is verified on the CPU before submission.

See [Linux CLI setup](LINUX.md) for the x86-64 archive. The CLI package runs directly. The desktop build has separate system library requirements.

See [Validation](VALIDATION_REPORT.md), [Economics](ECONOMICS.md), and the [release checklist](RELEASE_CHECKLIST.md) for platform and public-operation evidence.

## Local demo

From PowerShell 7 in the project directory, run the two-node Regtest demo. It mines, relays a payment, restores the receiver’s backup, checks the exact balance, and verifies both chains.

```powershell
./tools/demo.ps1 -Exe dist/Cairn-Wallet-0.7.0/Windows/cairn-rust.exe
```

Add `-Nodes 5 -TransferRounds 24` for a longer loopback run with five isolated nodes. It reports peer relay and convergence poll times, sampled process memory, database growth, and the final restored balance.

Set `$exe = (Resolve-Path 'dist/Cairn-Wallet-0.7.0/Windows/cairn-rust.exe').Path` in two PowerShell terminals. For a local build use `target/release/cairn-rust.exe`. Start a fresh isolated node.

```powershell
& $exe node start --network regtest --dir var/rust-demo --bind 127.0.0.1 --port 39771 --rpc-port 39772 --allow-local
```

In the second terminal, use two new wallet files. Enter passwords only in the prompt.

```powershell
$alice = (& $exe wallet create --network regtest --wallet var/rust-demo/alice.wallet | ConvertFrom-Json).address
$bob = (& $exe wallet create --network regtest --wallet var/rust-demo/bob.wallet | ConvertFrom-Json).address
& $exe mine local --network regtest --dir var/rust-demo --address $alice --count 4
& $exe tx transfer --network regtest --dir var/rust-demo --wallet var/rust-demo/alice.wallet --address $bob --amount 100000000 --fee 1000 --yes
& $exe mine local --network regtest --dir var/rust-demo --address $alice
& $exe wallet balance --network regtest --dir var/rust-demo --wallet var/rust-demo/bob.wallet
& $exe wallet backup --network regtest --wallet var/rust-demo/bob.wallet --out var/rust-demo/backup.wallet
& $exe wallet restore --network regtest --file var/rust-demo/backup.wallet --wallet var/rust-demo/restored.wallet
& $exe wallet rescan --network regtest --dir var/rust-demo --wallet var/rust-demo/restored.wallet
& $exe node shutdown --network regtest --dir var/rust-demo
& $exe chain verify --network regtest --dir var/rust-demo
```

One hundred million grains equal 1 CRN. To add a second independent local node, use another profile and ports, and add `--peer 127.0.0.1:39771 --allow-local`. No public seed addresses are bundled. For non-Regtest mining use `mine work`, which runs PoW at that network's current difficulty. Run `mine status` with the same network and profile to see the next block's target and work.

For transaction construction and transfers, choose `--priority economy|standard|priority` or supply a custom integer rate with `--fee-rate GRAINS_PER_KB`. Standard is the default. Existing scripts can specify a total fee with `--fee GRAINS`. For rate-priced payments, `--amount max` sends the maximum after fees. View node-local estimates with `cairn-rust node fee-estimates --network NETWORK --dir PROFILE`. See the [fee policy and compatibility notes](FEE_MARKET.md).

## Chain and wallet migration

Stop the old node and use its archival exporter to produce canonical `.block` files. Import them into a new Rust profile with `cairn-rust chain import --network NETWORK --dir NEW-PROFILE --file EXPORT-DIRECTORY`. To carry over an equal-work selection, specify the old verified tip with `--incumbent`. A fresh node can also sync from an archival peer. A legacy pruned profile needs an archival source to reconstruct all block bodies.

The 0.3 release also requires this export/import process for existing Rust format 1 profiles. Use the prior Rust executable for `chain export`. Verify the new profile with `chain verify` before switching. The confirmation history is rebuilt during import and can be queried with `wallet history`.

Use a verified encrypted wallet backup and restore to a fresh filename. Reconcile any pending sends in the old wallet first. Signed intents are stored separately from the key backup, so keep the wallet's intent directory for uncertain broadcasts. Inspect it with `wallet intents` and use `wallet rebroadcast --txid ID --yes`. Keep the original profile and backup until the new node's history and wallet amounts match.

Archival mode is the default. To create a pruned profile set `--prune-keep N` when initializing it and pass that same value on subsequent starts. The database keeps validated undo, block headers and transaction identity indexes. Full replay requires an archival source. The status command shows retention and storage counts. See [storage design](STORAGE.md).

## Verification

```sh
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --release --locked
cargo run --release --locked --example fuzz -- 30
cargo run --release --locked --example measure -- var/measurement 5000
```

Run the Windows loopback peer-churn check with `./tools/test-peer-churn.ps1 -Exe target/release/cairn-rust.exe -Connections 1500`.

See [Windows GNU build and packaging instructions](BUILD.md), [validation results](VALIDATION_REPORT.md) and the [source review](REVIEW.md) for the tested scope and platform limitations. Use isolated Regtest profiles for demonstrations and migration rehearsals.

The [release checklist](RELEASE_CHECKLIST.md) tracks platform verification and public operation separately.

## Installing the five-minute release

The 0.7.0 Mainnet and Testnet use new chain identities. Read FIVE_MINUTE.md before switching a node or wallet with balances on a two-minute chain.

On Windows, verify the distribution checksum, extract the Windows wallet package, and run .\Install-Cairn.ps1 from PowerShell. The per-user installer checks the package manifest and installs the wallet and CLI together under LocalAppData\Programs\Cairn. Open Cairn Wallet from the Start menu. The executable can also run directly from the Windows subfolder of the package.

On x86-64 Linux, verify the archive checksum with sha256sum -c, extract the archive and run ./install.sh. It verifies the payload and installs the standalone node, miner and CLI to ~/.local/bin. Pass --prefix /absolute/path to use a different location. The Linux archive is a CLI distribution.
