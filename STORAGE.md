# Chain storage and recovery

Cairn uses explicit archive format CRNDB002. See [the protocol](PROTOCOL.md) for the identity and index rules.

## Optional pruned storage

In **Cairn Node → Node setup**, enable **Pruned storage**, use a new profile folder, and set the **Retained block limit (MiB)**. Add an archival bootstrap peer for initial synchronization. The app defaults to archival storage for new profiles. Existing profiles keep their storage mode, and reopening an existing pruned profile reuses its saved limit. To change that limit, set the new value when restarting it.

The standalone CLI uses the same setting.

```powershell
cairn-node --network mainnet init chain.redb --prune-mib 2048
cairn-node --network mainnet serve chain.redb 127.0.0.1:49701 node.idn --peer ARCHIVAL_IP:49701 --public-wallet
cairn-node --network mainnet check-retained chain.redb
```

Create the node identity with `cairn-node --network mainnet create-identity node.idn`. The peer placeholder is an existing reachable Cairn archival peer. Use `--prune-mib MIB` with `serve` to resize an existing pruned database. Changing a limit is local and independent of network timing, fees, or fork choice. To switch modes, use another profile and synchronize from genesis. Cairn does not convert or delete an existing archive in place.

The budget applies to the encoded bytes of retained non-genesis blocks, including any retained side blocks. The minimum is 1 MiB, which fits the consensus block size limit. The node evicts the oldest accepted bodies until retained bytes fit the limit. Reducing the limit can discard bodies immediately, and increasing it keeps additional future bodies. The node keeps all validated headers, work, branch undo, UTXOs, activity, and compact filters. These and redb overhead use additional space. Redb reuses freed pages. Stop the node and run `cairn-node --network mainnet compact-pruned-db chain.redb` to reclaim free file space where possible.

The node validates each incoming block fully before pruning and commits the new block, indexes, pruning cursor and byte count together. Stored undo data still supports a reorganization crossing discarded blocks. Detached transactions from missing bodies cannot be restored to this node's mempool automatically. A pruned node can provide available bodies to peers and full headers to wallets and miners. When a fresh node or wallet cannot fetch a historical body, add a reached archival peer or wallet-sync node. A public wallet can combine a pruned peer's filters with an archival peer's bodies while maintaining its filter policy. A fresh scan with a pruned-only source stops at an unavailable match and preserves already scanned progress. Privileged Wallet clients requesting signing input records from discarded blocks also need an archival node.

Pruned storage uses CRNDB003. Older operators fail to open it. `check-retained` checks persisted storage indexes and available bodies, but independent genesis replay requires an archive. If the database was interrupted, stop its writer and use `cairn-node --network mainnet recover-pruned-db SOURCE NEW`. This repairs and verifies retained evidence on a separate copy. For recovery that requires full historical validation, synchronize from genesis using archival peers.

## Archive maintenance

- Start one process per archive. redb holds the file lock. Use a local disk and a directory controlled by the operator.
- On an interrupted or damaged database, stop its writer. Run `cairn --network NETWORK recover-db SOURCE NEW` on the original and a separate, unused destination on a volume with sufficient space. Keep the original until recovery completes.
- `cairn --network NETWORK verify DB` rebuilds the selected chain and every derived index in a temporary database. It requires space for a second index and archive. It verifies derived state against canonical stored records.
- An older incompatible archive requires fresh synchronization. A complete rollback to an internally valid snapshot requires comparison with reachable independent peers. Full replay cannot detect missing history newer than that snapshot.
- Reorganizations derive a fresh winning path using committed undo data. The working set for a deep fork grows with changed outpoints and blocks.
- Chain data and encrypted wallet backups have separate formats and restore procedures. Copy wallets using the wallet backup action or `cairn backup-wallet`. The archived blockchain contains no spending recovery material.
