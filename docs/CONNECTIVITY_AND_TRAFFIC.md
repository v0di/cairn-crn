# Connectivity, traffic, and node session validation

The Desktop `cairn` checkout is authoritative. This pass started from
`2f0dc95` plus the working changes documented in the
[independent app follow-up](INDEPENDENT_APP_FOLLOWUP.md).

## Node operation

Cairn Node maintains a separate running session for each opened profile. The
Overview lists those profiles as cards showing network, lifecycle state, and
available height and peer counts. The selected card scopes the chain and
connection details. Stop targets one session. The app signals all of its
sessions before it completes a window close. A stopped session's card can
reopen setup with its prior runtime settings and a new password prompt.

The first simultaneous startup test reproduced `wallet-kdf-busy`. Opening or
creating a node identity now queues behind other operator identity operations
in the process. Archive validation, networking, and ongoing node activity use
their existing independent workers. Each session owns its stop signal, join
handle, and status snapshot. The archive retains its existing database lock.
The card list is scoped to the open Node window. The node profiles remain on
disk and can be opened again after restarting the app.

## Transfer measurements

The original Wallet header and Android transfer controls already recognized
the `traffic` status object. The independent Wallet backend did not supply it.
The shared backend now reports both aggregate and endpoint samples through the
existing status and refresh operations. Desktop and Android reuse their
original transfer controls and expose endpoint breakdowns in details.

- The meter counts bytes actually read from or accepted by the TCP socket for
  encrypted traffic, including handshake records. Successive short I/O
  operations each count their returned length. Peeks, internal buffers, TCP/IP
  headers, retransmission by the operating system, and unsuccessful I/O
  consume no extra counter entries. A write count records local socket
  acceptance rather than delivery to the peer.
- Session totals retain completed requests. The Wallet scope resets when the
  selected endpoint, service mode, or network changes. A public Wallet can
  contact several short-lived connections per refresh. The endpoint breakdown
  groups those connections by address over the session. A steady sampling
  window with no transfers returns zero. The first sample has no rate.
- The meter uses saturating byte counts and a monotonic sample clock. It
  calculates bytes per second from actual elapsed time over intervals of at
  least one second. It retains up to 32 endpoint buckets. All traffic remains
  in the aggregate, including traffic outside that endpoint budget. Sampling
  uses the app's existing refresh schedule with no extra network requests.
  Labels use decimal multiples of 1,000 bytes.
- The Node Network tab shows the selected node's aggregate traffic across
  inbound and outgoing roles. Its expandable endpoint buckets cover outgoing
  peers. The Miner Connections tab shows aggregate and endpoint totals and
  rates for the current mining-service session.

## Identity and remaining connectivity work

The transport currently uses a provisional TLS certificate plus a mandatory
exporter-bound ML-DSA proof pinned to the expected server identity. The
hybrid key establishment and the ML-DSA proof establish key possession.
An IP address by itself supplies no trusted public-key binding for a previously
unknown node. Automatic first-use trust would change first-contact identity
authentication. This pass leaves the required pin checks and existing
connection formats in effect. Complete connection-code removal remains open
pending a first-contact trust design that satisfies the security requirement.

The full peer, blockchain, transaction, mining-worker, and service inspectors,
latency and historical telemetry, extended stress and soak runs, and
handset runtime checks remain open. This record covers the changes and
validation from this pass.

## Validation and packages

The Windows host used Rust 1.100.0. Android used the pinned project NDK,
JDK 21, and offline Gradle dependencies.

| Check | Result |
| --- | --- |
| `cargo fmt --all --check` | Passed. |
| `cargo clippy --locked --offline --all-targets --all-features -- -D warnings`, on the core and desktop manifests | Passed. |
| `cargo test --release --locked --offline --all-targets --all-features` | 37 core tests passed. The four isolated network tests took 63.56 seconds. |
| `cargo test --locked --offline --manifest-path wallet-ui/desktop/Cargo.toml --all-targets --features visual-fixtures` | 31 passed. One optional render benchmark was ignored. |
| Two-profile lifecycle | Regtest and Testnet bound different loopback listeners. The second stayed running after the first stopped. Both closed cleanly. Final desktop suite test group took 57.37 seconds for four tests. |
| Wire measurement | A loopback test independently verified partial reads and writes, exhausted I/O budgets, and the cumulative totals. Counter tests covered concurrency, saturation, idle windows and scope resets. |
| Wallet integration | Both authorized and public Regtest workflows passed in 27.90 seconds. Public mode verified aggregate and per-endpoint bytes alongside local transaction confirmation. |
| Windows releases | The exact Node, Miner, and Wallet executables opened and closed cleanly. Hashes matched after placement in `dist/independent/desktop`. |
| Android releases | 16 live and 16 preview unit tests passed, with release lint, arm64 and x86-64 native builds, signed development APK verification, and unsigned bundle packaging. Gradle took 7m 05s. See `dist/independent/android-development`. |
| Visuals | Native synthetic node cards were inspected at 980 points in dark mode and 450 points in light mode. See `dist/independent/screenshots`. |

The Android build reported an extra SDK platform directory and a native strip
warning. The package checks succeeded and the Windows executables and packaged
Android Rust libraries passed the targeted local build-path scan.
No before-and-after performance benchmark or extended soak was completed in
this pass.
