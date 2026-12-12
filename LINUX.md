# Cairn on Linux

The current Linux x86-64 downloads provide separate static Node, Wallet, and Miner command-line tools. Verify the download against the release checksums before extracting it. For example, install the Node CLI in your user account as follows.

```sh
sha256sum cairn-node-linux-x64.tar.gz
tar -xzf cairn-node-linux-x64.tar.gz
install -d "$HOME/.local/bin"
install -m 755 cairn-node-linux-x64/cairn-node "$HOME/.local/bin/cairn-node"
"$HOME/.local/bin/cairn-node" --help
```

Compare the printed digest with the matching `SHA256SUMS` entry obtained through the release verification process. Use the same steps with `cairn-wallet` and `cairn-miner` for those packages. The [build guide](BUILD.md) documents supported targets and the [local quick start](README.md#connect-to-a-local-node-by-address) shows how to connect the three tools on Regtest. Use a separate database and identity for each network.

Linux desktop builds require the platform libraries in the build guide. `tools/install-linux.sh` applies only to an integrated release directory that contains `Linux/cairn` and `SHA256SUMS`. Current package and guest test results are in the [engineering audit](docs/ENGINEERING_AUDIT_AND_RELEASE_REPORT.md).
