# Changelog

## 0.9.1

- Continue verifying wallet history in bounded background batches during catch-up.
- Reuse authenticated WalletSync connections and wake on node changes to the chain or mempool.
- Show observed pending transfers separately from confirmed funds. One configured node supplies observations in Trusted node mode. Public mode waits for two distinct node identities to agree.
- Keep confirmed wallet synchronization compatible with 0.9.0 nodes. Live pending activity requires updated nodes.
- Choose which Windows apps and command-line tools to install, and which shortcuts to create. Interactive Setup can install the latest stable GitHub release automatically after verifying its download.

## Production engineering audit

- Coordinate bounded block requests across peer sessions and keep transport alive when an individual block download stalls.
- Expose synchronization evidence in the CLI, Windows wallet, Android wallet and iOS source.
- Update Android connection and balance widgets in place during background refresh.
- Validate external wallet history structure and exact signed grain amounts before rendering.
- Carry Linux dependency findings into the release archive and evaluate the scoped RustSec match against an explicitly selected unaffected backend.
