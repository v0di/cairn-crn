# Cairn on Linux

The x86-64 Linux package includes the `cairn` CLI and a checksum-verified installer. Extract the package, then run:

```sh
sha256sum -c SHA256SUMS
sh ./install-linux.sh --prefix "$HOME/.local"
"$HOME/.local/bin/cairn" --help
```

See the [quick start](README.md) to mine and send on Regtest. The installer accepts an absolute prefix and uses an atomic replacement for the executable. Use a separate profile for each network.

A Linux desktop build uses the platform libraries in [Build Cairn](BUILD.md). The CLI package and its installer ran in an isolated offline x86-64 guest. [Validation report](VALIDATION_REPORT.md)
