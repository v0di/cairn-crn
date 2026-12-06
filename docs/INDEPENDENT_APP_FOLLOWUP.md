# Node and Wallet application follow-up

The working checkout is the Desktop `cairn` folder. This pass started from
`2f0dc9581ca3db40aaa809985834b6885231a3c0` and preserved the existing working
changes. Consensus rules, network identifiers, wallet encryption, and wallet
files use the existing formats.

## Node desktop

- Overview shows the local validated height, peer sessions, pending transaction
  count, uptime, archive size, chain work, and tip ID. Values come from the
  running node. Missing readings appear as unavailable.
- Node setup groups profile selection and credentials separately from listener
  settings and bootstrap codes. Settings groups public service opt-ins and
  appearance. The running configuration stays fixed until Stop node completes.
- Network displays the actual socket, advertised endpoint, public identity,
  connection code, and QR. The same code can be copied and scanned. The QR
  contains public node information.
- The app uses the Wallet and Miner typography, Phosphor icons, card styling,
  and both appearance themes. Stop remains available in the header while the
  worker runs. Shutdown signals the worker and waits for the node to close.

Source entry points are `wallet-ui/desktop/src/node_app.rs`,
`node_operator_view.rs`, and `node_fixture.rs`. The fixture entry is excluded
from production builds.

## Wallet

- The existing desktop and mobile presentation stays in use. The desktop
  navigation moves Mining and local node setup out of the visible Wallet flow.
  Existing node profiles remain on disk.
- The endpoint form offers Public network, Trusted node only, and Authorized
  node. Public network compares compact filters from at least two node
  identities. It starts with saved public endpoints and can learn signed
  service advertisements. Trusted node only uses one pinned endpoint and
  trusts that endpoint's filters. Authorized node retains access to previously
  saved authorized endpoints.
- Public connections pin the server identity and use a fresh client session
  identity. They use the established encrypted transport and do not transmit
  a wallet ownership identity to request balances. The wallet validates
  headers and finds owned outputs locally, checks matched block commitments,
  and signs locally. Public requests do disclose the block IDs being requested.
- A signed outgoing transaction is saved before broadcast. Its spendable inputs
  remain reserved until confirmation is observed in the locally verified
  history. A receipt indicates mempool acceptance. Public mode has no verified
  incoming mempool balance.
- Header and filter scanning advance in bounded batches. Their verified
  progress is available in the desktop Network view. The Android and iOS
  connection forms use the same Rust operations.

The shared implementation is in `src/wallet_public.rs`, `wallet_client.rs`,
`light_wallet.rs`, `header_chain.rs`, and `wallet_session.rs`. The desktop,
Android, and iOS presentation changes are confined to the existing client
trees.

## Remaining scope

Verified headers and compact-filter scan progress are in memory. Restart or
switching trust context requires a new scan. Gossip discovery still needs a
configured reachable starting endpoint. Distinct identities do not establish
independent operators, and header and matched-block verification do not by
themselves replay the full UTXO ledger. A confirmed outgoing payment that later
reorganizes out is not yet automatically re-reserved from the sent archive.
The historical operator implementation is still present in the desktop source
for existing test and fixture paths. Full removal, mobile device validation,
and the remaining end-to-end independent app requirements are separate gates
in [the independent services record](INDEPENDENT_SERVICES.md).

## Validation on Windows

The release and fixture binaries were built from this checkout using Rust
1.100.0 and the locked dependency graphs.

| Check | Observed outcome |
| --- | --- |
| `cargo fmt --all --check` and desktop manifest formatting check | Passed. |
| Root strict Clippy and desktop strict Clippy with all targets and features | Passed. |
| `cargo test --locked --offline --manifest-path wallet-ui/desktop/Cargo.toml --all-targets --features visual-fixtures` | 30 passed. One optional render measurement was ignored. |
| Full optimized core suite, `cargo test --release --locked --offline --all-targets --all-features` | 34 passed. The four network tests took 74.90 seconds. |
| Public and authorized Wallet Regtest integration | Both passed the optimized rerun in 22.69 seconds. |
| Windows optimized Node and Wallet, without fixture support | Both opened and closed cleanly. Artifact copies match their SHA-256 manifests. |
| Windows native previews | Seven captures with synthetic data, including light and dark and a 450-point Node layout. The narrow header was corrected after a status word wrapped in the first capture. |
| Android offline build | Two Rust ABIs, 16 live and 16 preview unit tests, release lint, aligned and signed development APK, and unsigned release AAB. |
| Build path review | The Windows executables and both Rust ABIs in each Android package were scanned for the local Windows build path. No occurrences were found. |

The first unoptimized run exceeded the mining deadline in the prior authorized
wallet integration. The initial optimized public-wallet fixture also mined on
a different node before it had received the relayed transaction. The fixture now
checks for that relay and continues to require independently verified
confirmation and release of the wallet's reservation. The optimized rerun
passed both cases.

The Windows artifacts are in `dist/independent/desktop`. Android development
artifacts are in `dist/independent/android-development`. The previews and their
checksums are in `dist/independent/screenshots`. Each package directory has
its own `SHA256SUMS`. This pass used no real wallet funds or public mining.
Android handset and iOS runtime checks remain open.
