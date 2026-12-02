# Cairn node connection by address

## Contract

The desktop and mobile wallets connect to a Cairn wallet listener at a hostname or IP and a TCP port. Node selection uses the current Cairn chain. The first wallet-protocol request is a chain status check. A wrong chain, failed TLS verification, or failed write to local settings leaves the previously selected node intact. A save records the endpoint, chain identity and, if provided, the operator's certificate fingerprint. Existing wallet files remain usable.

The listener uses TLS 1.3 and ALPN `cairn-wallet/2`. Clients with a blank fingerprint check the certificate chain and hostname or IP against the bundled Mozilla roots. An explicit fingerprint pins the exact SHA-256 of the leaf certificate's DER bytes. The client verifies proof of key possession through rustls in either case. Obtain a private node's fingerprint independently from its operator. The application never learns a pin from an unverified connection.

The node keeps a private, versioned self-signed TLS identity in its own profile. Normal restarts and address or port changes on the same chain profile reuse that identity. Operators can supply a CA-issued full certificate chain and matching private key using regular PEM files. If a certificate manager provides symlinks, use their resolved files. Store the node profile and key where only the node’s OS account can read or modify them. The address is `host:port` or `[IPv6]:port`. The listener uses a framed Cairn protocol over TLS, so a normal web browser cannot test the wallet API.

## Execution and verification

1. Change the core wallet protocol, identity storage, node options, and saved-connection validation.
2. Replace the active clients' invitation UI with the address form and operator connection details. Keep payment QR functionality.
3. Verify local TLS, configured certificates, restart, chain mismatch, invalid saved data, replacement failure, and wallet operations. Run the core and client suites and build the supported local packages.
4. Record platform and real-device results and the exact update boundary.

## Desktop wallet-only connection and mobile QR

- On desktop, select the wallet network and open **Network → Connect to wallet endpoint**. Enter the node's wallet endpoint, an optional name, and the SHA-256 certificate fingerprint for a privately issued certificate. A CA-issued certificate uses the public trust option with the fingerprint left blank. Use the wallet port from the operator's connection details.
- Saved network entries show **Local node** or **Wallet endpoint**. An external entry can be tested, selected, renamed or removed. Starting, stopping, mining and generating a connection QR require a locally managed node.
- On the node operator's desktop, open a running local node and choose **Wallet connection details**. Use the copy icons beside the endpoint or fingerprint to copy the full value, or choose **Show connection QR** to share both details together. A QR contains public connection configuration. It can expose a private hostname or LAN address to anyone who sees it.
- On Android, use **Network → Connect to wallet endpoint → Scan connection QR**. Review the endpoint, fingerprint and scanned chain before choosing **Connect**. Network switching requires a separate action. Manual entry is available from the same form. Check a private certificate fingerprint with the operator through a trusted channel, even if a scan filled it in.
- A connection QR is `cairn-node:1:` followed by unpadded base64url of canonical UTF-8 JSON containing `address`, `network` and `fingerprint` in that order. The full string is limited to 600 bytes. The parser validates normalization and rejects unknown versions, extra fields, duplicates and noncanonical encodings. The code contains no private keys, RPC secrets or invitations. It supplies the same inputs as manual entry. Scanning performs no network operation.
- New workspace connections save the endpoint, trust and selection in one settings update after a successful TLS and chain check. Existing external connections from the preceding address release remain readable through their per-node trust files. Reconnecting with changed trust requires an explicit confirmation. Use the updated client for connections saved in the updated workspace format.

## Exposure and migration

### Transfer activity and node types

The header keeps network and connectivity above the selected connection type. Every locally managed profile shows **Local node** with a stack icon. External wallet access shows **Wallet endpoint** with a wallet icon. The header and cards use the same presentation for all local storage policies.

The selected node stays at the top, even when offline or excluded by a filter. Desktop filters cover all three networks, connection type and observed local status. Android lists saved wallet endpoints across networks and uses the last explicit connection test for inactive endpoint status. The filter UI does not start extra network tests.

On desktop, **Connect to a local node** opens a choice between **Create node** and **Open local profile**. Opening a profile adds the folder to Saved nodes for later use. **Connect to wallet endpoint** opens the address form on both desktop and Android. In the Network list, local nodes use the network symbol and wallet endpoints use lightning. Green signals a running local node or a reachable endpoint. A red slashed symbol signals a stopped node or a failed connection. Saved endpoints with no current observation use a neutral lightning symbol.

For a local node, the header measures application bytes read and written on the node's P2P TCP sockets since process start. For a wallet endpoint, it measures encrypted TCP payload bytes, including TLS handshakes, for the selected saved endpoint in this wallet process. Foreground and wallet-watch traffic share the same counter. TCP/IP headers, operating system retransmissions, administrative RPC and unrelated device traffic are outside these measurements. The node's P2P counters are available through authenticated local status.

Rates use the difference between monotonic samples on existing status refreshes. A first sample provides totals while rates warm up. A disconnect or switch clears the prior rate sample. Local totals reset on node restart. External totals reset when the last worker for that wallet endpoint releases the session or the wallet process quits.

Any client that can reach the wallet listener can request public chain data and submit an already-signed transaction through the ordinary mempool. The listener exposes the wallet API allowlist. Operator administration stays on authenticated loopback RPC. Existing per-IP and total worker caps, message limits, transport deadlines, and bounded wallet change waits apply. Public hosting increases resource load and permits correlated wallet queries by the connected node. Use a private-network bind and firewall scope for a personal node. The public connection has no expiring invitation or device token.

Legacy wallet connection records require adding the node by address once after upgrading the node and phone together. Wallet keys and blockchain records use their existing formats. The bundled trust roots are updated with the wallet builds and do not inherit roots or revocation information from the device OS.

Sources: [rustls verifier requirements](https://docs.rs/rustls/0.23.46/rustls/client/danger/trait.ServerCertVerifier.html), [Mozilla trust-root bundle](https://docs.rs/webpki-roots/1.0.12/webpki_roots/), [RustSec rustls advisory list](https://rustsec.org/packages/rustls.html).

## Validation on Windows, 2026-12-01

- Pinned Rust 1.100.0, Windows GNU target, JDK 21 and Android NDK 30.0.16248370. Source was staged from the Desktop working tree based on `f8d26cb` with its existing local changes preserved.
- `cargo test --release --locked --offline` passed 42 tests. The first sandboxed run failed when Windows denied local sockets. The rerun used permission to bind disposable loopback nodes. It verified alternate certificate rejection, trusted hostname mismatch, ALPN rejection, wrong-chain rejection, reconnect after restart, concurrent clients, node settings persistence and replacement failure. The existing synthetic backup, payment, ledger and six-process network tests also passed.
- `cargo clippy --offline --locked --all-targets -- -D warnings` passed for core. The 15-second seeded parser campaign processed 604,512 endpoint mutations, 604,761 transaction inputs, 604,579 block inputs and 603,632 frame inputs without a crash.
- `tools/test-address-listener.ps1` verified graceful stop and restart with the same wallet port and fingerprint on isolated Mainnet, Testnet and Regtest profiles. It issued no transactions and mined no blocks.
- `cargo test --offline --release --manifest-path wallet-ui/desktop/Cargo.toml` passed 25 default tests, with four ignored cases reported by the harness.

- The two isolated desktop operator tests passed against the new CLI. The Windows wallet release executable opened and exited with code 0 using a disposable profile. The earlier workspace desktop client also passed its Windows compilation check after an obsolete wallet-open call was removed.
- The shared mobile Rust bridge passed two host tests. Both Android native ABIs compiled. The Android build passed nine JVM tests and strict release lint. The live APK and unsigned bundle passed the artifact scan, signature checks for the APK, 16 KiB page alignment and bundletool validation.
- The rebuilt APK's signer differs from the last verified installation. No authorized physical phone was available, and the installed app and its data were preserved. An in-place update requires the signing configuration used for that installation. Real WAN or cellular operation and Xcode builds were outside the checks.

- The first Windows package scan detected absolute build paths. Both binaries were rebuilt with the documented source, target, registry, and toolchain path mappings. The rebuilt wallet passed startup and graceful exit. The rebuilt node passed restart checks on all three chains. The complete 737-file package passed the privacy scan with zero findings, and the copied files matched the checksum manifest.
- The tested package is in `dist/Cairn-Wallet-0.8.8-Address`. The running nodes and installed phone retain their previous release so the transport can be upgraded together. Existing chain databases and wallet files require no deletion.
