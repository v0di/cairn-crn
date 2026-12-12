# Address-only Cairn connections

The previous implementation took a version-1 invitation with a network,
socket address, and expected node identity. The TLS handshake used a
provisional certificate. Cairn verified an exporter-bound ML-DSA proof using
the identity from the invitation before opening a service channel. A signed
discovery advertisement described its author's key and service offer. The
baseline `cargo test --release --locked --offline --test transport` run passed
three tests.

## Connecting

Enter an IP address and explicit port, such as `192.0.2.1:39491` or
`[2001:db8::1]:39491`. Both are documentation examples. Choose the network in
the application. The listener, public wallet, mining, and peer switches
retain their operator settings. LAN endpoints can be entered manually.
Regtest address-only connections are limited to loopback. Automatic
advertisements still follow the existing network-specific routing rules.

The Node app accepts bootstrap addresses. The Wallet and Miner ask for a
trust decision once on unknown endpoints. The review identifies the network
and address. An endpoint proves possession of its key, and first contact at
an unknown address relies on the user accepting that key. Confirm changed
identities through a known operator channel before replacing a pin.

Examples with reachable local test services

```powershell
cairn-node --network regtest init node.redb
cairn-node --network regtest create-identity node.idn
cairn-wallet --network regtest create wallet.cpw
cairn-node --network regtest serve node.redb 127.0.0.1:39491 node.idn --open-peers --public-wallet --public-mining
```

Leave the node running. In a second terminal, replace `ADDRESS` with the
receiving address printed when creating the disposable wallet.

```powershell
cairn-wallet --network regtest --node 127.0.0.1:39491 --trust-on-first-use --trust-configured-node balance wallet.cpw
cairn-miner --network regtest --reward ADDRESS --node 127.0.0.1:39491 --trust-on-first-use --once
```

Wallet compares multiple sources by default. The example deliberately
chooses single-node filter trust for an isolated local test. Interactive
CLI users can omit `--trust-on-first-use` and answer the prompt. A batch CLI
requires the flag for a new endpoint. Wallet and Miner accept
`--replace-node-trust IP:PORT` for an explicit replacement of a configured
address's pin. Node operators can specify `--replace-peer-trust IP:PORT`
alongside the corresponding `--peer IP:PORT` at startup.

On desktop and mobile Wallet, enter the address again to review the changed
key. Continue only after confirming the change with a known operator. The
desktop Miner offers the same decision when adding the address again. A
failed or declined review preserves the previous saved key. Registered
private-wallet access follows the node operator's authorization policy.

## Wire compatibility and storage

The TLS ALPN offer includes `cairn/2` and `cairn/1`. Version 1 keeps the
existing introduction and requires an expected identity. Version 2 uses a
separate TLS exporter context and appends the canonical genesis ID to the
introduction. The signed transcript includes the network, requested service,
keys, nonces, expected identity field, and genesis. The expected identity
field can be all zeros for first contact on public services. The private
Wallet service requires a pin plus its existing admission policy.

Before the version-2 proof, the listener returns one status byte. Zero
continues the handshake. Values 1 to 4 indicate wrong network, wrong
genesis, wrong pin, or unavailable service. These preliminary failure
statuses can end an attempt. Success still requires the signed proof,
including proof from the client, and the existing acknowledgement.
When a client negotiates version 1 with an old listener, a configured pin
can still be used. Address-only first contact fails with an upgrade
message. It never retries version 1 without a pin.

The standalone Wallet and Miner share a per-user bounded trust catalog.
Bootstrapping nodes keep a separate catalog beside each chain archive.
Writes compare against the previously observed pin under a file lock.
The new settings are staged, flushed, and atomically renamed. Discovery
does not rewrite a saved binding. Wallet workspaces decode legacy
invitation-backed records into canonical endpoint and fingerprint fields
with the saved pin intact. The next successful settings write persists
the migrated representation. A partial migration can be retried.

Wallet workspaces retain one saved address per node identity. CLI trust
records and node bootstrap pins are keyed by network and normalized address.
Signed discovery records remain bounded, expiring peer candidates. An
advertisement only supplies the key to verify on that candidate's connection
and confers no authority to update saved wallet, miner, or bootstrap pins.

Desktop local node profiles also read older bootstrap strings. When the
catalog next saves, valid entries become structured addresses with their
existing pins. The setup form displays the addresses and applies stored pins
only to the matching network and endpoint. Use current clients with the
migrated settings. A pinned wire connection to a version-1 node still works.

## Verification map

The changes were developed against `3df7a353646c96d7091e2d4b95fd64f98ea5fa94`.
Connection tests used disposable profiles and loopback sockets. The suite
opened isolated Mainnet and Testnet genesis archives. Mining and value
transfers used Regtest.

| Area | Implementation | Test evidence |
| --- | --- | --- |
| Address validation and trust catalog | `src/address_connection.rs` | `tests/address_connections.rs` checks normalized IPv4 and IPv6, network scoping, pin persistence and stale replacements, and real loopback bootstrap. |
| Transport and authorization | `src/transport.rs`, `src/node.rs` | `tests/transport.rs` checks cross-network rejection, wrong keys, role denial, and bounded encrypted frames. The transport unit test forces a version-1 listener over IPv6 loopback. |
| Wallet first contact and migration | `src/wallet_client.rs` | `tests/clients.rs` checks that an explicit confirmation precedes selection and that a failed identity check preserves the stored pin and active node. A simulated leftover partial write plus a held settings lock preserves the committed legacy file. Reopening and retrying migrates the record with its original pin. |
| Node discovery, real jobs, and state convergence | `src/node.rs`, `src/service_discovery.rs`, `src/bin/cairn-miner.rs` | `tests/network.rs` exercises five nodes through synchronization, partition, reorganization, and recovery, checks disabled services, and verifies the independent Miner accepts an IP and port and saves the proved identity. |
| Client builds and screens | `wallet-ui/desktop`, `wallet-ui/android`, `clients/ios` | The Windows suites include rendering at narrow and wide widths, node profile migration, validation, connection state, and lifecycle tests. Android has JVM checks for the live and preview variants. |

### Windows run

Rust 1.100.0, Windows x86-64 GNU target, offline locked dependencies, and
`RUST_TEST_THREADS=1`. The initial three-test transport baseline passed.
The full optimized core run and the final focused rerun covered 45 passing
tests in combination. The four network tests took 90.63 seconds in that
rerun, including the five-process case. The independent Miner process
accepted a block and its persisted pin matched the server identity.

```powershell
cargo test --release --locked --offline --all-targets --all-features
cargo test --release --locked --offline --all-features --test network --test parsers --test release --test transport -- --nocapture
cargo test --release --locked --offline --all-features --test clients
cargo fmt --all --check
cargo fmt --manifest-path wallet-ui/desktop/Cargo.toml --all --check
cargo clippy --locked --offline --all-targets --all-features -- -D warnings
cargo clippy --manifest-path wallet-ui/desktop/Cargo.toml --locked --offline --all-targets --all-features -- -D warnings
cargo test --manifest-path wallet-ui/desktop/Cargo.toml --locked --offline --all-targets --features visual-fixtures
cargo build --manifest-path wallet-ui/desktop/Cargo.toml --locked --offline --features visual-fixtures --bins
```

The restricted Windows runner returned `Access is denied` while creating
disposable core and desktop archives. Both checks passed with regular file
permissions.
One five-node run hit the fixture's startup deadline. Another reached the
balance check but returned an explicit `busy` response. The balance assertion
now waits within the existing fixture deadline and retries only a typed
`busy` rejection. It still checks exactly 5,000,000,000 spendable grains. The
final focused run passed. The startup timeout was not reproduced in that
run. Neither the production retry budget nor the startup deadline changed.

The Windows desktop suite passed 34 tests, with one optional rendering
measurement ignored. All three fixture-capable Windows executables built.
They rendered the Wallet address form, the Wallet address QR, Node setup,
and Miner connections using synthetic data at 980 × 690 and 800 × 690.
ZXing 3.5.4 decoded the actual captured QR to `192.0.2.1:39491`.

### Mobile run

Gradle and Java 21 checked the Android live and preview variants. The JVM
suites passed 16 tests per variant and `lintLiveRelease` passed. The Android
NDK build succeeded for `arm64-v8a` and `x86_64`. The debug APK built with both
native libraries. Signature verification and 16 KiB ZIP alignment checks
passed. Its SHA-256 is
`46429b85e4996a53e0e114ef441d7a5e7a3bc2d664137ab56e2b086ad4eef6df`.
iOS received the source-level connection flow. The Windows environment has
no Xcode toolchain.

```powershell
.\tools\build-android.ps1 -Ndk $AndroidNdk -Offline -NativeOnly -Destination var/android-jni
$env:CAIRN_ANDROID_LIBS = (Resolve-Path var/android-jni).Path
Set-Location wallet-ui/android
.\gradlew.bat --offline --no-daemon --max-workers=2 testLiveDebugUnitTest testPreviewDebugUnitTest lintLiveRelease assembleLiveDebug
```

The network evidence is from local loopback. LAN reachability, internet
reachability, and mobile device interaction are outside that evidence.
