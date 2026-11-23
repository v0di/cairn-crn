# Cairn CLI on Linux x86-64

The CLI archive contains a statically linked Linux x86-64 executable. It runs as your normal user and needs a writable profile directory. The current local distribution uses `cairn-linux-x64.tar.gz`.

```sh
sha256sum -c cairn-linux-x64.tar.gz.sha256
tar -xzf cairn-linux-x64.tar.gz
cd Cairn-Rust-0.3-linux-x64
sha256sum -c SHA256SUMS
./cairn-rust --help
./demo.sh
./cairn-rust node start --network regtest --dir var/cli-demo --bind 127.0.0.1 --port 39771 --rpc-port 39772
```

In a second terminal in the same folder, create two local demonstration wallets. Enter the password at each prompt. Substitute the printed receiving addresses for the placeholders in the next commands.

```sh
./cairn-rust wallet create --network regtest --wallet var/cli-demo/miner.wallet
./cairn-rust wallet create --network regtest --wallet var/cli-demo/receiver.wallet
./cairn-rust mine local --network regtest --dir var/cli-demo --address MINER_ADDRESS --count 4
./cairn-rust tx transfer --network regtest --dir var/cli-demo --wallet var/cli-demo/miner.wallet --address RECEIVER_ADDRESS --amount 100000000 --fee 1000 --yes
./cairn-rust mine local --network regtest --dir var/cli-demo --address MINER_ADDRESS
./cairn-rust wallet balance --network regtest --dir var/cli-demo --wallet var/cli-demo/receiver.wallet
./cairn-rust node shutdown --network regtest --dir var/cli-demo
./cairn-rust chain verify --network regtest --dir var/cli-demo
```

The transfer is 1 CRN from the Regtest network. For an additional local peer, use an independent profile directory and distinct ports. Add `--allow-local` on both nodes and `--peer 127.0.0.1:39771` on the second node.

For a profile migration, stop the old daemon and import the validated archival export into a new profile. Restore a copy of the encrypted wallet backup, then verify its address and balance. The attached package licence, dependency inventory and notices cover the CLI.
