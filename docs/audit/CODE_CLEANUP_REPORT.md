# Code and project organization

- Replaced eager per-request body sending with a shared bounded per-session response queue. Preserved CRN1 traffic framing, existing ingress limits and consensus decoding.
- Replaced Android status-triggered screen reconstruction with in-place updates. Navigation, settings, wallet scope changes and physical layout changes still select or construct their views normally.
- Reused the existing peer registry and wallet RPC commands to carry synchronization evidence. No ledger, fee, signature, address, or encrypted wallet format was replaced.
- Retained compatibility client trees and their known build entry points. The active Windows, Android and iOS clients still follow the repository's documented launch paths. Build products, generated snapshots and node data stay in ignored or separately staged directories.
