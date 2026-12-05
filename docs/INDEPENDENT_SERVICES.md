# Cairn independent services

The source baseline is commit `807c04b`. The previously installed Windows and Android clients still use their existing wallet workspace. Nothing is deployed on public networks by this work. The new services preserve the same consensus engine, Argon2d profile, genesis blocks, wallet envelopes, address rules and mandatory encrypted transport.

## Local validation

Run the Rust toolchain pinned in `rust-toolchain.toml`. The end-to-end tests need disposable loopback sockets. They create no Mainnet or Testnet transactions.

```powershell
cargo fmt --all --check
cargo clippy --locked --all-targets --all-features -- -D warnings
$env:RUST_TEST_THREADS = '1'
cargo test --release --locked --all-targets --all-features
cargo build --release --locked --bin cairn-node --bin cairn-wallet --bin cairn-miner
```

The baseline library tests initially hit Windows socket permission error 10013 in the restricted runner. The exact pre-change test binary passed all four tests when rerun with loopback permission.

### Observed validation on December 5, 2026

The Windows host used Rust 1.100.0 and eight logical CPUs. All mining and traffic ran on disposable Regtest node processes. Mainnet and Testnet tests opened isolated genesis profiles only.

| Check | Result |
| --- | --- |
| `cargo test --release --locked --offline --all-targets --all-features -- --nocapture` with `RUST_TEST_THREADS=1` | **33 passed**. The four network tests took 103.78 s, including the five-node sync, partition and recovery fixture. |
| `cargo clippy --locked --offline --all-targets --all-features -- -D warnings` | Passed. |
| `cargo clippy --locked --offline --manifest-path wallet-ui/desktop/Cargo.toml --all-targets -- -D warnings` | Passed for the wallet, node and miner targets. |
| Deterministic parser campaign | 28,672 mutations, all seed truncations and four oversized checks passed. The test measured 0.050 s inside the campaign. |
| Lightweight verification | The three-block branch with work 8 beat the four-block branch with work 7 in both verifiers. The full node reversed the losing outputs and reconciled with genesis replay. |
| Public services | Closed roles, wrong server fingerprint, role boundaries, advertised capabilities and two-source filter agreement passed. A template from one node produced a block accepted by another. The lightweight wallet matched 5,000,000,000 immature grains locally. |
| Observed latency | The one-block, two-node filter scan and matched-body lookup took 95 ms after header sync. The separate miner process took 2,701 ms from launch to one accepted Regtest block. These are individual observations from the local fixture. |
| OSV and licence metadata | Windows core 111 dependencies and desktop 243 dependencies checked. OSV returned zero matches on both inventories. This is scoped to the queried target and locked versions. |

## Run three commands against a disposable node

Use two terminals in an empty directory. The example uses Regtest with an IPv4 loopback listener. Secure password prompts are interactive.

```powershell
cairn-node --network regtest init chain.redb
cairn-node --network regtest create-identity node.idn
cairn-node --network regtest serve chain.redb 127.0.0.1:49371 node.idn --public-wallet --public-mining
```

```powershell
cairn-wallet --network regtest create demo.cpw
$Reward = cairn-wallet --network regtest address demo.cpw
$Node = Read-Host 'Paste the public node details printed by cairn-node'
cairn-miner --network regtest --node $Node --reward $Reward --once
cairn-wallet --network regtest --node $Node --trust-configured-node balance demo.cpw
```

The first block reward is immature. A second node can use `--open-peers` plus `--peer NODE` to synchronize on the isolated network. Give the wallet both nodes and omit `--trust-configured-node` to use the two-node filter policy. `--discover` allows the client to expand its explicit seed list using signed, unexpired records. A node details string contains a network, address, and server identity fingerprint. It does not grant permissions.

Use `cairn-wallet ... sign demo.cpw RECIPIENT AMOUNT_GRAINS FEE_GRAINS payment.tx` to review and save a signed transaction. The independent `broadcast payment.tx` command relays those exact bytes. A missing receipt leaves the file available for status reconciliation or a repeat broadcast of the same transaction.

## Added wire roles

The existing channel authenticates roles 3 and 4 in the same network-bound transcript. The caller proves possession of a fresh client key. Public roles have separate admission switches. Both are off unless requested when starting the node. Existing Peer and Wallet role numbers, dispatch and on-disk profiles retain their prior behavior. Older binaries reject unknown roles.

| Request byte | Wallet sync | Mining | Payload |
|---|---|---|---|
| 1, status | Yes | Yes | Empty |
| 4, submit transaction | Yes | | Canonical transaction bytes |
| 6, historical block | Yes | | 64-byte block ID |
| 8, submit block | | Yes | Canonical block bytes |
| 17, headers | Yes | Yes | One-byte count and 1–24 64-byte block locators |
| 18, compact filter | Yes | | 64-byte block ID |
| 19, generic template | | Yes | Empty |
| 20, service catalog | Yes | Yes | Empty |

Headers are returned after the first locator on the active branch, up to 64 records. The response body is a one-byte count followed by canonical 218-byte headers. Header clients independently validate network, parent, heights, difficulty, work, median time and future-time policy. A reported height does not affect chain selection.

Filter version 1 uses the committed block ID to key a domain-separated SHA3 hash. It maps unique output owners and input outpoints to a sorted Golomb-Rice stream with `P=19` and `M=784931`, following the compact-filter construction principles in BIP 158. The encoded filter is a one-byte version, a big-endian 32-bit element count, then MSB-first Rice deltas. Padding is zero and at most seven bits. Duplicates after range reduction are retained. The 64 KiB parser cap and 16,384-element limit cover valid Cairn blocks. New filter rows commit with the block and indexes. Earlier blocks use the canonical archive fallback. A bounded 64-entry process cache serves repeated reads. Full replay checks committed filter rows against independently recomputed filter bytes.

Filters are outside the header commitment. A wallet may require agreement by two authenticated node identities, or explicitly trust one configured node with discovery disabled. A disagreement triggers historical block retrieval and independently checked witness commitment. Filtering is local. Block requests still reveal matching block times to the remote service, and authenticated peers can collude. This is lightweight verification of work and inclusion.

Generic template version 1 returns a 218-byte canonical header with zero nonce and witness root, an unsigned 64-bit advertised fee total, a 16-bit transaction count and length-prefixed candidate transactions, all big-endian. The template never includes a reward address. The node shares a five-second cache keyed by tip and mempool revision. The client derives permitted subsidy and rebuilds the coinbase and witness commitment locally. The current independent mining engine builds subsidy-only work because it cannot prove arbitrary template inputs unspent. It accepts the same Argon2d work and can submit to any configured node serving the verified branch.

Peer request 21 publishes the authenticated sender's service advertisement. The signed version-1 record encodes network, capability bits, issued and expiration times, canonical TCP endpoint, node public key and signature. Advertisements last 30 minutes. Direct publication checks the authenticated peer and observed IP. A relayed record must carry the original signature and resolves only to its signed network and address. Clients bound connection attempts and exclude repeated identities and discovered address groups. The current catalog is bounded and ephemeral.

Public roles have four wallet and two miner sessions per node, in addition to the existing global inbound and network-prefix limits. They keep frame limits, deadlines and request budgets, with a pacing interval of 45 ms and 60 ms respectively. Nodes enabling either opt-in service also restrict the legacy per-address and reward-address requests on ordinary open peer sessions to explicitly pinned peer identities.

## Desktop tools

The desktop package builds separate `cairn-node-desktop` and `cairn-miner-desktop` executables. The Node app opens or creates a profile directory, configures the listener, bootstrap peers and service switches, displays chain work and storage size, and stops its own node. The Miner app needs a public mining service and a CAIRN reward address. It shows measured hashes, session time, accepted blocks and active worker settings. Each tool owns its own worker and shuts it down when the window closes. The installed wallet remains on its current launch path.

## Acceptance gates still open

- The desktop, Android and iOS wallet clients still use the existing wallet workspace. Wallet UI cutover, removal of integrated operator and mining views, and interactive parity tests remain open.
- The wallet command verifies and scans from genesis for each invocation. Persistent verified header and wallet scan checkpoints, mempool accounting, pending reservations, application-level connection life cycle, missed-event recovery and measured mobile battery use remain open.
- The miner excludes template transactions until fee and prevout validation are available. Template subscriptions and long-run profiling remain open.
- Privacy and admission testing does not establish anonymity, public node independence, or safety under sustained malicious load. Signed service records are authenticated capability claims.
- Cross-platform packages, independent installation evidence, managed update paths and GitHub cutover need validation on the complete implementation. No source or package has been published as part of this pass.

| Attachment criteria | Implementation and current gate |
| --- | --- |
| 1–6, 19 | Separate operator and miner executables and a lightweight Wallet CLI are available in source. Integrated desktop Wallet controls and the mobile backend still await cutover. |
| 7–11, 16–18, 20–21 | Public wallet requests require no ownership identity. The CLI supports explicit trust, bounded signed discovery and multiple endpoints. Persistent discovery and unattended first run without any configured trust anchor still need implementation. |
| 12–15 | Verified header and local filter scanning cover confirmed balances and history. Local review and signing use the existing owner keys. Persistent wallet synchronization, unconfirmed accounting and visual client integration remain open. |
| 22–31 | CPU mining constructs reward transactions locally and uses verified headers. Cross-node submission works on the isolated fixture. Mining currently builds subsidy-only blocks. Provider failover under sustained load still needs evidence. |
| 32–35 | Wallet, node and temporary session keys remain separate. Consensus and cryptographic vectors are exercised by the core suite. Private remote administration and release-wide security validation remain open. |
| 36–40 | Cross-platform application runtime, packaging and the full release acceptance criteria are still open. |

Technical references are [BIP 157](https://bips.dev/157/), [BIP 158](https://bips.dev/158/), [BIP 22](https://bips.dev/22/), [FIPS 203](https://csrc.nist.gov/pubs/fips/203/final) and [FIPS 204](https://csrc.nist.gov/pubs/fips/204/final).
