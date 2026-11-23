# Cairn engineering review

The review started on 2026-11-23 from `470072d6ad1ec7922749bd6294d258468fd49093`. The Git checkout was clean. The working source matched the tracked source, with differences in 11 historical evidence files kept in place. The Windows shortcut points to Wallet 0.6.7 from `b7e24b6f028725e2f2a5cc7bf81c2d7d69693ed5`. The package contains the Windows CLI, Android 0.6.5 APK and unsigned AAB, and 737 verified payload entries. The Linux x86-64 CLI ships separately.

The default clients are `wallet-ui/desktop` and `wallet-ui/android`. The `desktop`, `clients`, and `mobile` trees remain in scope where they build or have a release entry point. The native bridge in `mobile/rust` serves Android and iOS. The current wallet interface has no iOS package. CI configuration and actual device or operating-system execution have separate evidence.

## Review checklist

| Area | Main boundaries | Verification |
| --- | --- | --- |
| Consensus and blockchain | `src/codec.rs`, `consensus.rs`, `ledger.rs`, `node.rs`, `store.rs`; `PROTOCOL.md` and `ECONOMICS.md` | Consensus vectors, independent UTXO model, monetary conservation, cumulative-work fork test, and three-network genesis isolation and replay |
| Storage and recovery | `src/store.rs`, `rpc.rs`, `wallet.rs`, `commands.rs`; `STORAGE.md` | Integrity and pruning tests, process restart, disposable disk-full guest, encrypted restore, and migration from a previous binary |
| Peer discovery and node lifecycle | `src/node.rs`, `wire.rs`, `phone.rs`, `wallet_client.rs`, desktop operator | Core discovery and partition tests, loopback churn, multi-node demo, independent node starts and selection, invitation expiry and revocation |
| Wallet and payments | `src/wallet.rs`, `phone_wallet.rs`, `wallet_client.rs`; desktop and Android request handling | Exact amount, authorization, restart and intent tests, spend limit and cross-context behavior |
| Desktop and mobile | `wallet-ui`, `clients`, `desktop`, `mobile` | Native Windows package and fixture renders, Android Gradle tests and package inspection, device state and macOS/iOS tooling availability |
| Mining and performance | `src/consensus.rs`, `desktop-shared`, `examples`, `tools/demo.ps1` | CPU/GPU parity, mining and shutdown tests, storage and RPC timings, sustained loopback and process resource sampling |
| Security boundaries and release | `mobile/rust`, local credential files, all lockfiles, CI, and packaging tools | Source review, dated OSV inventories, platform and licence checks, artifact and secret inspection, exact binaries and checksum verification |

## Evidence and work in progress

- Scratch logs, synthetic profiles, and test outputs are under `var/review-068`. Publish only the scrubbed summaries under `evidence`.
- The Windows baseline passed 26 Rust core and 10 default or explicitly selected desktop checks. Core and primary desktop formatting and strict Clippy passed. Three local-only primary/follower pairs each mined the expected first block and independently replayed it. The results include network identity and foreign network rejection.
- The Linux desktop locks `zbus_names`, `zvariant`, and `zvariant_derive` through AccessKit's AT-SPI accessibility stack. RustSec lists them as unmaintained following consolidation into `zbus` 6. These entries describe maintenance status. [Names](https://rustsec.org/advisories/RUSTSEC-2026-0371.html) [Wire format](https://rustsec.org/advisories/RUSTSEC-2026-0370.html) [Derives](https://rustsec.org/advisories/RUSTSEC-2026-0372.html)
- The Android device check saw an offline ADB entry. Baseline Gradle validation, an Alpine guest package run, and the sustained node workload are in progress. The live Desktop and phone profiles are outside the tests.

## Confirmed findings and changes

| Finding | Scope and impact | Repair and planned evidence |
| --- | --- | --- |
| A rejected password consumed payment approval | Shared phone-wallet and workspace authorization. A correct retry returned `payment-review-expired` even though the user had reviewed the amount and fee. | A failed password no longer consumes the existing review. Successful signing consumes it before persistence or network submission. The phone regression now checks wrong password, a correct retry against the same review, and rejection of a duplicate authorization. The updated test reproduced the failure on the original core. |
| Android retained parts of the old draft after a node change | The app reset the review and balance but kept the recipient and amount and left old callbacks in the same context. | Active node changes reset all private view state and advance the context. Compile and lint the changed app, and inspect the related core selection and context tests. |
| Android could report a backup saved before its stream closed | Some document providers report write errors on `close` or revoke access to a destination. The app could queue success followed by an error. | Report success only after the stream closes successfully. Request truncating output, handle refused access, and scope the callback. Native Android build and lint cover this path. A provider-level device test requires an authorized Android runtime. |
| Release metadata only checked legacy clients | The release script could pass despite disagreement between the primary wallet's sources. The coordinated check described an earlier wallet generation. | Track and verify the primary desktop version and Android version/build separately. Keep the legacy installation and iOS source package bound to their own metadata. |
| The loopback churn harness treated any admission delay as an immediate node failure | The first run stopped at a one-second connection timeout. Once inbound slots are occupied, a queued connection may time out while the node stays responsive. The script was present locally and absent in the Git checkout. | Use bounded, measured connection attempts, require 1,500 completed connections, validate authenticated status and replay, and record handles and threads. The rerun against the existing binary completed 1,500 connections and closed cleanly. |
