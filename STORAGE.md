# Archival storage and recovery

Cairn uses explicit archive format CRNDB002. See [the protocol](PROTOCOL.md) for the identity and index rules.

- Start one process per archive. redb holds the file lock. Use a local disk and a directory controlled by the operator.
- On an interrupted or damaged database, stop its writer. Run `cairn --network NETWORK recover-db SOURCE NEW` on the original and a separate, unused destination on a volume with sufficient space. Keep the original until recovery completes.
- `cairn --network NETWORK verify DB` rebuilds the selected chain and every derived index in a temporary database. It requires space for a second index and archive. It verifies derived state against canonical stored records.
- An older incompatible archive requires fresh synchronization. A complete rollback to an internally valid snapshot requires comparison with reachable independent peers. Full replay cannot detect missing history newer than that snapshot.
- Reorganizations derive a fresh winning path using committed undo data. The working set for a deep fork grows with changed outpoints and blocks.
- Chain data and encrypted wallet backups have separate formats and restore procedures. Copy wallets using the wallet backup action or `cairn backup-wallet`. The archived blockchain contains no spending recovery material.
