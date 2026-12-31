# Cairn independent services

The source baseline is commit `807c04b`. The previously installed Windows and Android clients still use their existing wallet workspace. Nothing is deployed on public networks by this work. The new services preserve the same consensus engine, Argon2d profile, genesis blocks, wallet envelopes, address rules and mandatory encrypted transport.

## Authorize a wallet in Cairn Node

1. In desktop Wallet, open **Network → Connect to wallet endpoint** and choose **Authorized node**. Create or unlock the connection identity and copy its full public ID. Use the identity for the same network as the selected node.
2. In Node, select the profile in **Overview** and check its folder name and network in the header. Under **Network → Authorized wallets**, paste the 128 hexadecimal characters and choose **Authorize wallet**. Confirm the ID with the wallet owner over a trusted channel. Never request their password, backup or spending key.
3. The wallet owner enters the node address and verifies the node fingerprint shown in **Network → Public connection details**. They can then connect using the authorized identity.
4. To withdraw access, choose **Revoke** beside the identity and confirm the profile and full ID. Existing private connections close. The separate public sync, mining and peer settings still apply.

The Node app saves up to 256 distinct identities per local profile in its profile catalog. Changes work while the node is running or stopped. Keep the catalog with your operator configuration. A second Node window cannot change a running profile. Reopen the app if another window edited the profile while stopped. The CLI uses its own explicit `--allow-wallet` arguments.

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
| Repeated Regtest workload | Two passes took 41.181 s and 44.692 s. Peak aggregate working set was 533.73 MiB and 533.31 MiB for the runner and up to six disposable nodes. See `var/independent-evidence/network-repeat.json`. |
| Windows CLI packages | Three portable ZIPs in `var/independent-windows`. Two independently populated build directories produced identical executable hashes. Package scans reported zero matches. Extracted binaries verified three distinct genesis profiles, preserved an archive during wrong-network verification, and agreed after recovery. The restricted sandbox blocked archive creation on the first attempt. The same smoke test passed with regular Windows file access. |
| Linux CLI packages | Three static x86-64 tarballs in `var/independent-linux`. The unprivileged offline Alpine guest ran the exact binaries, verified their hashes and genesis profiles, rejected the wrong network and recovered a copy. Linux OSV returned zero matches across 113 dependencies. The test is a launch and archive smoke test. |
| Mobile Rust bridge | Four Windows-hosted tests passed, including concurrent close, handle limits and encrypted recovery. |
| Windows desktop tests | 27 passed and one optional render measurement was ignored. The initial sandboxed run returned Windows access-denied errors for disposable wallet and node profiles. Both checks passed when rerun with normal file and loopback access. |
| Android build | Gradle completed the offline development APK and unsigned AAB build. Both files and their SHA-256 manifest are in `var/independent-android`. The Android build retains the existing wallet workspace. |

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
$Node = '127.0.0.1:49371'
cairn-miner --network regtest --node $Node --reward $Reward --once
cairn-wallet --network regtest --node $Node --trust-configured-node balance demo.cpw
```

The first block reward is immature. A second node can use `--open-peers` plus `--peer 127.0.0.1:49371` to synchronize on the isolated network. Enable the public wallet service on both nodes and omit `--trust-configured-node` to use the two-node filter policy. Miner and public Wallet clients discover additional signed services from a configured seed by default. Use `--no-discover` to restrict them to configured endpoints. `--discover` remains accepted. See [address connections](IP_CONNECTIONS.md) for first-use confirmation and how the client remembers the verified key.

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
| 22, wallet change | Yes | No | Empty or the last 64-byte change revision |
| 23, pending snapshot page | Yes | No | 64-byte change revision and optional 64-byte transaction ID cursor |
| 24, compact filter batch | Yes | No | One-byte count and 1–8 distinct 64-byte block IDs |

Wallet clients schedule the next bounded scan as soon as the previous catch-up batch returns. Known wallets on Public and Trusted connections can scan confirmed activity while locked. Android and iOS do this while foregrounded and resume on return. A connected node can wake a waiting WalletSync session when its tip or mempool changes. See [Cairn connection protocol](../CONNECTION.md#local-operation-and-discovery) for snapshot limits and trust rules.

Request 24 returns, in the same order as the request, one four-byte big-endian length per ID followed immediately by that filter. A zero length means that filter was unavailable. Responses with a trailing field, a truncated field, or an individual length above 64 KiB fail. A canonical filter is required before a response can count toward agreement. This request consumes one ordinary filter request allowance and the same rate allowance per requested ID. A node can still answer request 18. Clients fall back to individual requests when the node explicitly rejects request 24 as unsupported.

Incoming pending funds are shown separately from spendable funds. An observed outgoing transaction reserves any verified wallet inputs. Transfers recorded in the local signed outbox retain their reservations when the outcome is uncertain. A pending observation can be reversed by eviction, restart or a chain reorganization. Confirmation requires the normal verified block scan.

The apps can keep up to 128 unresolved signed payments per wallet owner and network in a workspace. A second payment needs separate confirmed inputs. An unconfirmed change output cannot fund it. The wallet locks the owner's outbox, rechecks the reviewed inputs, and saves the signed bytes before submission. On first access it verifies and imports the old single record. A confirmed payment is archived before the pending record is removed. A retry from **Activity → Check payment** uses the same signed transaction and requires authorization.

Pending times are approximate. Public and Trusted wallets show the local save time for their own sends and first observation in the current session for other pending activity. Authorized wallets use the node's arrival time when available. Confirmed rows show the block time. A node can forget a payment after restart. If the wallet still holds a signed record but the node has no matching transaction, check its status before retrying.

Headers are returned after the first locator on the active branch, up to 64 records. The response body is a one-byte count followed by canonical 218-byte headers. Header clients independently validate network, parent, heights, difficulty, work, median time and future-time policy. A reported height does not affect chain selection.

Filter version 1 uses the committed block ID to key a domain-separated SHA3 hash. It maps unique output owners and input outpoints to a sorted Golomb-Rice stream with `P=19` and `M=784931`, following the compact-filter construction principles in BIP 158. The encoded filter is a one-byte version, a big-endian 32-bit element count, then MSB-first Rice deltas. Padding is zero and at most seven bits. Duplicates after range reduction are retained. The 64 KiB parser cap and 16,384-element limit cover valid Cairn blocks. New filter rows commit with the block and indexes. Earlier blocks use the canonical archive fallback. A bounded 64-entry process cache serves repeated reads. Full replay checks committed filter rows against independently recomputed filter bytes.

Filters are outside the header commitment. A wallet may require agreement by two authenticated node identities, or explicitly trust one configured node with discovery disabled. A disagreement triggers historical block retrieval and independently checked witness commitment. Filtering is local. Block requests still reveal matching block times to the remote service, and authenticated peers can collude. This is lightweight verification of work and inclusion.

Generic template version 1 returns a 218-byte canonical header with zero nonce and witness root, an unsigned 64-bit advertised fee total, a 16-bit transaction count and length-prefixed candidate transactions, all big-endian. The template never includes a reward address. The node shares a five-second cache keyed by tip and mempool revision.

The standalone Miner prefers a template containing payments on its verified tip. It checks the header, transaction structure, signatures against the supplied keys and block limits. It builds the coinbase for its own reward address with the subsidy plus the advertised fees, preserves the payment order and recomputes the witness root. While hashing an empty block it checks for new payments between batches at most once every five seconds. A payment arriving after the last check can still miss the block.

The provider validates ownership, unspent outputs, maturity and fees against its chain when building a template. A header-only Miner cannot independently establish those facts. A dishonest provider can waste mining work by offering invalid spends or overstating fees. Every full node checks the complete block independently on submission, including proof of work, inputs, rewards and fees. The wire format and consensus rules are unchanged.

Peer request 21 publishes the authenticated sender's service advertisement. The signed version-1 record encodes network, capability bits, issued and expiration times, canonical TCP endpoint, node public key and signature. Advertisements last 30 minutes. Direct publication checks the authenticated peer and observed IP. A relayed record must carry the original signature and resolves only to its signed network and address. Clients bound connection attempts and exclude repeated identities and discovered address groups. The current catalog is bounded and ephemeral.

### Automatic peer discovery

On each authenticated peer connection, Cairn exchanges signed listening endpoints before catch-up and repeats the exchange during synchronization. The receiver verifies the signature, chain network, expiry, and the directly announcing peer’s observed IP. Nodes remember verified announcements for up to an hour and restore unexpired records from their database on restart. They connect directly to reachable learned endpoints using the announced identity. A bootstrap node can be stopped after its peers have found a direct path to one another.

Mainnet and Testnet share loopback endpoints only over loopback sessions, private IPv4 endpoints within the same /24, unique-local IPv6 within the same /64, and shared IPv4 endpoints over connections whose local and remote addresses are both in 100.64.0.0/10. Node peering, WalletSync, and Mining discovery apply these scoped rules on both send and receive. The operating system must select a source in the same scope before a learned private endpoint is dialed. The peer book retains its 64-record limit with at most 16 new scoped records outside Regtest. Public subnet diversity and the existing connection caps remain in effect. Regtest continues to exchange only loopback endpoints. Two distinct identities discovered on the same private network still depend on that network and its operators.

Wallet retains up to 32 unexpired signed service offers in memory for its current connection session. Miner also remembers up to 32 discovered providers per network across restarts after authentication and successful header synchronization. If the preferred provider is offline, Miner can try these saved endpoints with fresh authentication. Remove an endpoint or disable discovery to clear saved discoveries. They must offer the requested role, prove their announced identity, match the chain and genesis, and agree with any explicit pin for the address. Discovered offers do not become saved trust entries. Trusted and Authorized Wallet connections continue using their explicitly selected nodes. Miner remembers the discovery setting across restarts. On desktop, entering an address can identify its authenticated mining network for review and save it there. The active network and reward address stay under the operator’s control.

With a blank advertised endpoint, a wildcard listener uses the authenticated connection’s local address and the listen port, in the listener’s address family. This setting never changes the bind address or opens a firewall port. A loopback-only listener remains reachable only on that computer. For a shared LAN or private overlay, point the nodes at a common same-network bootstrap reachable over that path. For internet peering, announce an address other peers can reach. NAT and firewalls may prevent a direct peer path, and Cairn does not perform port forwarding or relay traffic between otherwise unreachable nodes. Upgrade the bootstrap and connecting nodes to exchange scoped endpoints. Previous versions continue to exchange public endpoints and Regtest loopback records with the same encoding.

Public roles have four wallet and two miner sessions per node, in addition to the existing global inbound and network-prefix limits. They keep frame limits, deadlines and request budgets. WalletSync charges 45 ms per request or per filter in a batch. A connection can use up to 16 units immediately, including after time spent verifying headers. Further requests wait for the charge to clear before dispatch. The miner interval is 60 ms. Nodes enabling either opt-in service also restrict the legacy per-address and reward-address requests on ordinary open peer sessions to explicitly pinned peer identities.

## Desktop tools

**Node → Network** shows the selected profile's listener, permissions and authorized wallets. Choose **Add node** for a new profile or **Configure and restart** for a stopped profile. A running node keeps its public service settings until restart. An existing profile selected through the add form requires a second review of its stored settings. The setup password is cleared on profile changes.

**Miner → Connections** selects the network and lists eligible nodes. Switching networks clears the previous reward address. **Settings → Automatic stop** saves limits in the miner's local `limits.json`, separate from endpoint pins. Zero disables a numeric limit. The timer measures elapsed session time including connection and verification. The block limit counts node acknowledgments, including the last accepted block. External power and temperature requirements stop mining if their readings become unavailable. The monitor checks before mining and once per second. A stop requests cancellation and waits for outstanding work to exit. These controls apply to desktop mining sessions. The CLI has its own controls.

Overview samples the whole Miner process, including its UI and verification workers. CPU usage is measured from process time relative to elapsed time and available logical processors. Resident memory includes the working set. Windows reads the highest reported current processor clock, power status, process time and working set through the Windows APIs. Linux reads CPU 0's reported frequency and supported CPU package or die temperatures from sysfs. The thermal limit is available on Linux with a supported sensor. Unavailable readings display a dash. The app does not estimate electricity use. The Windows native boundary is limited to read-only calls in `miner_hardware.rs` using the existing `windows-sys` 0.61.2 dependency. Outputs are initialized and bounded, and no handles are retained.

Activity displays the exact accepted candidate's encoded size, nonce, timestamp, payment count, fees and reward. The transaction count includes the reward. Acceptance by a node does not establish eventual maturity or continued inclusion after a reorganization. The wallet's transaction details use the recorded block height and label pending entries Unconfirmed.

References for hardware reporting include [Windows process times](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-getprocesstimes), [processor information](https://learn.microsoft.com/en-us/windows/win32/power/processor-power-information-str), [power status](https://learn.microsoft.com/en-us/windows/win32/api/winbase/nf-winbase-getsystempowerstatus), [working set](https://learn.microsoft.com/en-us/windows/win32/api/psapi/nf-psapi-getprocessmemoryinfo) and [Linux hardware monitoring](https://docs.kernel.org/hwmon/sysfs-interface.html).

The desktop package builds separate `cairn-node-desktop` and `cairn-miner-desktop` executables. The Node app opens or creates a profile directory, configures the listener, bootstrap peers and service switches, displays chain work and storage size, and stops its own node. The Miner app uses the existing Cairn fonts, palette, cards and Phosphor icons. Its Overview, Mining, Connections, Activity and Settings views show measured rates, session history, workload presets and authenticated node tests. It needs a public mining service and a CAIRN reward address. Each tool owns its own worker and shuts it down when the window closes. The installed wallet remains on its current launch path.

Build the normal Miner executable or render a synthetic Miner preview with the development-only fixture feature.

```powershell
cargo build --release --locked --manifest-path wallet-ui/desktop/Cargo.toml --bin cairn-miner-desktop
cargo run --locked --manifest-path wallet-ui/desktop/Cargo.toml --features visual-fixtures --bin cairn-miner-desktop -- --fixture overview dark 980 690 "$PWD/miner-overview.png"
```

The fixture renders the real app interface with synthetic session data. The output path must be new. To exercise the other pages, use `mining`, `connections`, `activity`, or `settings` in place of `overview`.

The Miner layout tests cover all five screens at 450 and 980 points in both themes. They check that cards fit within the window gutters, including Activity cards with full block IDs. The native captures in `var/independent-evidence/miner-final` show the two Overview themes, CPU setup, Connections, Activity and narrow Settings. The reward-address action sends keyboard focus to the address field.

The December 6 Windows x64 Miner build is available locally at `var/independent-desktop/cairn-miner-desktop.exe` with a `SHA256SUMS` file. This optimized executable is unsigned. The full desktop run passed 27 tests before the final Miner layout fixes, and the focused Miner and shared UI tests cover those fixes.

In the Desktop `cairn` checkout, open the Node and Miner executables in `dist/independent/desktop`. The CLI packages, Android development builds, screenshots and verification records are in neighboring folders under `dist/independent`. Each artifact folder includes a SHA-256 manifest.

## Acceptance gates still open

- The desktop, Android and iOS wallet clients still use the existing wallet workspace. Wallet UI cutover, removal of integrated operator and mining views, and interactive parity tests remain open.
- The wallet command verifies and scans from genesis for each invocation. Persistent verified header and wallet scan checkpoints, mempool accounting, pending reservations, application-level connection life cycle, missed-event recovery and measured mobile battery use remain open.
- Independent fee and prevout verification would require additional data beyond the header-only miner's view. Template subscriptions and long-run profiling remain open.
- Privacy and admission testing does not establish anonymity, public node independence, or safety under sustained malicious load. Signed service records are authenticated capability claims.
- Cross-platform packages, independent installation evidence, managed update paths and GitHub cutover need validation on the complete implementation. No source or package has been published as part of this pass.

| Attachment criteria | Implementation and current gate |
| --- | --- |
| 1–6, 19 | Separate operator and miner executables and a lightweight Wallet CLI are available in source. Integrated desktop Wallet controls and the mobile backend still await cutover. |
| 7–11, 16–18, 20–21 | Public wallet requests require no ownership identity. The CLI supports explicit trust, bounded signed discovery and multiple endpoints. Miner persists verified discoveries after initial contact. An unattended first run still requires a configured trust anchor. |
| 12–15 | Verified header and local filter scanning cover confirmed balances and history. Local review and signing use the existing owner keys. Persistent wallet synchronization, unconfirmed accounting and visual client integration remain open. |
| 22–31 | CPU mining constructs reward transactions locally and uses verified headers. Cross-node submission works on the isolated fixture. The standalone miner includes the provider's validated payments. Provider failover under sustained load still needs evidence. |
| 32–35 | Wallet, node and temporary session keys remain separate. Consensus and cryptographic vectors are exercised by the core suite. Private remote administration and release-wide security validation remain open. |
| 36–40 | Cross-platform application runtime, packaging and the full release acceptance criteria are still open. |

Technical references are [BIP 157](https://bips.dev/157/), [BIP 158](https://bips.dev/158/), [BIP 22](https://bips.dev/22/), [FIPS 203](https://csrc.nist.gov/pubs/fips/203/final) and [FIPS 204](https://csrc.nist.gov/pubs/fips/204/final).
