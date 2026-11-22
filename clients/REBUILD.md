# Cairn wallet clients

The client presentation trees start here. The Rust ledger, wallet envelope, signatures, payment proofs, and pairing trust model are shared with the node.

## Delivery order

1. Build and test a shared session layer against existing local.wallet files, named wallet files, and saved node credentials. Keep wallet contents at their original locations.
2. Build a distinct desktop client and native Android and iOS clients from new presentation files. Apply the same warm light and charcoal dark design, semantic states, and field behavior to each platform.
3. Run the setup, lock, wallet switch, node pairing, exact payment review and submission, receive, and activity flows on supported hosts.
4. Promote the new entry points only after native builds and compatibility tests pass. Record results and retain the existing entry points until then.

## Session and storage contract

- Network contexts isolate profile metadata, node credentials, wallet selections, payment approvals, and cached reads. A selected wallet always starts locked. Wallet session data and verification tasks are scoped to the selected context.
- An untouched installation, an inaccessible wallet store, and an existing locked wallet are different states. Existing CairnRust child directories and platform application-private roots keep their current meaning.
- Use public address, encrypted wallet envelope and node RPC formats as specified by the current core. No private data or credentials belong in diagnostics or notifications.
- A payment review expires and may be used once. An uncertain broadcast retains a durable intent and requires a status check. Currency is calculated in grains.
- A pairing invitation conveys its issuer and fingerprint, not user-supplied trust. Validate through the existing paired TLS protocol. A local desktop node uses the existing authenticated profile, without exposing its admin token.
- Node events and outcome notices use timestamp, severity, title, and a bounded detail summary. Balance visibility affects every amount displayed by the client.
- Import copies an encrypted backup to a new wallet only after validation. Removing a saved reference must not delete the encrypted wallet. Backup requires the wallet password again.
- Use the implementation and checks in this tree as evidence. Record supported features and remaining host or SDK limitations explicitly.

## Presentation

Light uses warm paper and graphite with evergreen. Dark uses layered charcoal with a brighter teal accent. Balances use fixed-width numbers. Network and freshness must be visible wherever a balance is reported. The desktop prioritizes keyboard navigation and switches to a compact sidebar at narrow widths. The phone uses four bottom destinations and pushes payment and scanning steps.

The lock screen is the first surface for an existing wallet. An unlock animation may reveal the wallet only after authentication and while the same session is active. A lock immediately clears private views. Native reduced-motion settings take precedence over animated motion.
