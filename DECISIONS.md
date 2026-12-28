# Cairn architectural decisions

- Refresh wallet balance and the first activity page against the same committed state. Use a node-session revision to skip repeated work and keep schema and consensus state independent of application polling.
- Persist a verified release sequence beside the pinned root. Failed release verification changes neither executable nor policy state. Distribution remains an operator action.

- Keep the cap and target pace. The deliberately incompatible cutover uses fresh chain identities and spending rules. Consensus labels and hash domains are fixed protocol bytes and changing them creates a different chain.
- Use RustCrypto and Ring for published primitives. TLS 1.3 requires the standardized hybrid key exchange, and both endpoints prove their independent signing identity inside TLS. The temporary certificate alone grants no access.
- Use a single network socket with service-specific admission. Bootstrap peers supply connection information and blocks. Every node computes its own chainwork and independently validates history.
- Give block submissions up to 30 seconds for the response to begin, including validation and durable commit. Keep the eight-second transfer deadline and wire-byte budget once that response starts. A timeout leaves acceptance uncertain, so a reconnect must check the block's status before a retry.
- Keep the atomic write boundary across archive, UTXOs, owner lookup, header and work index, active history, and undo. Reopen verifies database integrity and the committed head; full verification replays into a fresh archive.
- Prune encoded block bodies only, in the same redb transaction as the fully validated block and derived indexes. A separate format records the retained arrival suffix. Keep undo for deep reorganizations. Fail closed when a wallet requires a discarded verified body. See [storage](STORAGE.md#optional-pruned-storage).
- Keep user-facing executable and package names simple. Separate wallet and node roots and keep compatibility decisions explicit.
- Preserve the Android and iOS native shells and share wallet logic in Rust. Run desktop I/O on a dedicated worker that joins on shutdown. The legacy desktop entry point depended on the previous node and storage API.

- Add explicit public service roles to the established authenticated channel. Keep ephemeral client keys outside wallet recovery and node identity files. Keep compact filter metadata outside consensus, and require explicit source trust when using it. The independent CPU miner includes payments from full-node templates and checks signatures locally. Full nodes validate inputs and fees. See [independent services](docs/INDEPENDENT_SERVICES.md).
