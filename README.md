# Cairn

<img src="branding/mountain.svg" width="100" height="56" alt="Cairn mountain logo">

Cairn is a SHA-256 Proof-of-Work payment network. The Rust implementation includes a full node, CLI wallet, miner, disk-backed UTXO validation and native desktop and phone wallets. It uses the existing protocol 1 genesis identities, addresses, transaction encodings and encrypted wallet backup format.

## Build

```sh
cargo build --release --locked
cargo build --release --locked --manifest-path desktop/Cargo.toml
```

Use the Rust version in `rust-toolchain.toml`. On Windows open `cairn-wallet.exe` with `cairn-rust.exe` alongside it. The default Windows wallet directory is `%LOCALAPPDATA%\CairnRust`. Wallet files stay on the device. Node operations use a separate authenticated service bound to loopback. See the [native phone app guide](mobile/README.md) for setup and builds.

The Windows wallet update is under `dist/cairn-wallet-windows-x64-banking-041`. Open `cairn-wallet.exe` with the companion node executable in the same folder. `wallet-release.json` ties the Windows release to the Android APK, Android App Bundle and iOS source archive. [Phone app builds](mobile/README.md)

The wallet opens on Overview. The account panel shows the spendable balance. The Funds breakdown shows confirmed, pending, immature and reserved funds in one place. Use the left sidebar for wallet overview, transfers, activity, backup, node controls and phone pairing. The sidebar adapts to icons in a narrow window. The overview also offers quick actions for payments and activity. Choose **Receive** to display the receiving QR or copy the address. Choose **Connect my phone** to show a time-limited pairing QR for the selected node with phone access enabled. The top bar switches networks, refreshes the wallet, hides balances, and switches between light and dark appearances.

The wallet starts locked. In **Wallet & backup**, select a file from **Saved wallets** or choose **Browse wallets…**, then enter its password and select **Unlock wallet**. The animated status confirms when the wallet locks or an unlock succeeds. The app remembers successfully unlocked wallets on the selected network. **Remove shortcut** removes a location from the list and keeps the wallet file.

Click **Your wallet** in the top bar to open the same saved wallets for the current network. The chooser can also browse wallet files, open the creation form, or start restoring a backup by asking for its destination.

Choose **Create wallet…** to select Regtest, Testnet, or Mainnet, review or change the destination, and confirm a password. The app switches to the new wallet's network after creation succeeds.

**Save backup…** saves an encrypted copy of an unlocked wallet. To restore, choose **Set restore location…**, enter the backup password, and select your encrypted copy with **Restore backup…**.

In **Node & mining**, use **Browse…** under **Node data folder** to select or create a folder. **Start node** enables phone access on the local network. Use **Connect my phone** to pair an Android or iOS wallet on the same Wi-Fi. **Check connection** checks the selected profile for a running node. Small notifications appear near the bottom and fade automatically. Errors stay visible longer than confirmations. [Phone pairing guide](mobile/README.md)

Desktop wallet password fields include a show and hide button. In **Node & mining**, choose **CPU** or **GPU**, an unlocked wallet's reward address, and up to 100 blocks per job. **Stop mining** stops the job between batches. GPU mode requires graphics compute support. The app verifies every returned nonce on the CPU before ordinary node validation.

**Activity** shows a card per transaction with its net amount, block, confirmations and a copyable ID. **Send** shows the total spendable balance and checks how much fits in one payment. If enough funds exist across the wallet and the 128-input limit prevents the payment, **Split this payment** shows the maximum for that transfer including the fee.

See [Linux CLI setup](LINUX.md) for the x86-64 archive. The CLI package runs directly. The desktop build has separate system library requirements.

The desktop refreshes the selected node and unlocked wallet in the background. The phone refreshes the visible wallet or activity tab while in the foreground, and marks stale values when it loses contact with its paired node. Both use green for successful or positive states, red for failures or outgoing activity, and yellow for warnings or unsettled balances. See [Validation](VALIDATION_REPORT.md), [Economics](ECONOMICS.md), and the [release checklist](RELEASE_CHECKLIST.md) for platform and public-operation evidence.

## Local demo

From PowerShell 7 in the project directory, run the two-node Regtest demo. It mines, relays a payment, restores the receiver’s backup, checks the exact balance, and verifies both chains.

```powershell
./tools/demo.ps1 -Exe dist/cairn-wallet-windows-x64-banking-041/cairn-rust.exe
```

Add `-Nodes 5 -TransferRounds 24` for a longer loopback run with five isolated nodes. It reports peer relay and convergence poll times, sampled process memory, database growth, and the final restored balance.

Set `$exe = (Resolve-Path 'dist/cairn-wallet-windows-x64-banking-041/cairn-rust.exe').Path` in two PowerShell terminals. For a local build use `target/release/cairn-rust.exe`. Start a fresh isolated node:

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
## New wallet workspace preview

The CAIRN 0.5.0 candidate has new desktop, Android, and iOS clients. See [candidate builds and compatibility](clients/README.md) for setup, wallet recovery, and node pairing.
