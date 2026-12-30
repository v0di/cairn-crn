# Live wallet validation

## Rebuilt nodes and wallet heights

The node chain height is reported by the active endpoint. Wallet verified and scanned heights describe the synchronization in progress. If the connected node is rebuilt, unlocking keeps the existing scan and separately retains the checkpoint’s stronger verified work. A replacement branch can verify and scan from genesis while the app displays its last authenticated balance as cached. A deep fork can be checked separately if it fills the side-header budget. The wallet remains read-only until a reachable source serves the strongest verified tip, or a replacement becomes stronger by cumulative work. Reusing an address with a new identity still requires explicit trust confirmation.

## Locked wallet scan

Public and Trusted connections can verify headers and scan confirmed activity for a known wallet while the app is open and the wallet is locked. A file discovered on disk needs an authenticated address in the wallet catalog before it can scan while locked. Authorized connections use the node's own wallet index and wait for unlock before asking for wallet-specific data.

The read-only scan uses the same public receiving address already shown in the wallet catalog. It keeps public-chain scan progress in application memory. Locking drops signing and cache keys and clears pending views and payment approvals. Locked responses expose synchronization progress only. Encrypted checkpoints are opened and written after authentication. A locked cold start verifies and scans independently, and the app reconciles that progress with the authenticated checkpoint when the wallet is unlocked. Android and iOS pause the foreground loop and use [scheduled mobile scans](../mobile/README.md#background-synchronization-and-transaction-alerts).

Compact filters arrive in bounded pages of up to eight per peer. This removes up to seven filter request round trips per peer and per page. Each requested filter still counts against the node's existing rate and session budgets. Header verification still checks every new proof and uses cumulative work for fork selection. The existing quorum, trusted-node selection, filter validation, verified block commitments, and per-height application rules apply throughout catch-up and reorganization.

## Automatic node fallback

Save at least one additional endpoint on the wallet's network, using the same connection mode as your preferred node. The wallet tries eligible saved nodes when the preferred endpoint is offline or cannot supply synchronization data. Connection details show when it uses a backup. The preferred node stays selected in saved settings.

Public mode keeps its independent header checks and two-node filter policy. Trusted mode accepts filters from the specific nodes explicitly saved in Trusted mode and ties its encrypted scan checkpoint to that trusted set. Changing the set can require a rescan. Authorized connections require the existing wallet connection identity at each endpoint. If an authorized backup reports a height behind the last active source, the wallet waits for it to catch up. Reviews prepared against an authorized endpoint require a fresh review after changing sources.

For a scan blocked by pruning, include an archival WalletSync endpoint among the eligible saved nodes. The wallet checks retrieved bodies against verified headers and keeps the pending or cached state distinct from a fully scanned balance.

The update starts from the published Cairn 0.9.0 revision `00255876c4d4172fa85f19a1d71532f839f6d841`. The changes cover the shared wallet engine, the WalletSync service, Windows and Android, and the iOS source. The validation uses disposable Regtest wallets and nodes.

## Acceptance checks

| Area | Verification |
| --- | --- |
| Catch-up | Grow the chain beyond one eight-block scan batch, check that partial progress is reported without offering a spendable view, then check the final balance against independently calculated rewards. |
| Trusted node | Receive a pending transaction from one configured node. An incoming 1.25 CRN is pending and the spendable balance is still zero. A refresh using the known revision returns unchanged. |
| Public mode | One identity cannot complete the two-node scan. Once both authenticated identities relay the transaction, show it as pending. After a mined confirmation, the pending amount returns to zero and the confirmed balance becomes 1.25 CRN. |
| Outgoing funds | The sender reserves the full input, reports the exact amount and fee in Activity, rejects a duplicate approval, and removes the reservation after a verified confirmation. |
| Client packages | Verify Windows desktop tests and installer payload, Android unit tests and lint for the existing variants, APK integrity, and iOS source compatibility where the platform tools are available. |

## Commands and initial findings

Use `RUST_TEST_THREADS=1 cargo test --release --locked --test clients -- --nocapture` for the isolated wallet fixtures. The existing CI uses serial execution for this suite. Two parallel tests initially exercised the shared KDF admission guard and received `wallet-kdf-busy`. The initial serial run resolved that contention and exposed a fixture assertion that expected scanning to start in the very first header round. The fixture now allows the header phase to complete before requiring an eight-block intermediate scan.

The serial 0.9.1 run passed all four tests in 74.48 seconds on Windows x64 with Rust 1.100.0. In the disposable loopback Regtest fixture, the already synchronized single trusted-node wallet showed the pending payment 1.05 seconds after starting the sender's authorized submission. After adding the second source, the receiver completed its new two-source scan and showed the pending payment in 3.46 seconds. These are single observed runs. The first includes signing and submission, and the second includes rescanning after the trust-mode change.

The subsequent serial `cargo test --release --locked --offline --all-targets --all-features -- --nocapture` passed 55 tests, including the five-node synchronization and reorganization scenario. Strict Clippy passed with `cargo clippy --release --locked --offline --all-targets --all-features -- -D warnings`. The repeat wallet fixture observed 0.96 seconds with the trusted node and 2.77 seconds after the two-source rescan.

The Windows update helper passed 12 deterministic checks covering version ordering, release metadata, download origin, attachment size and checksum handling. With the official GitHub release still at 0.9.0, the helper declined it when run with a simulated current version of 0.9.1. It then downloaded that real release, positively verified the exact SHA-256 advertised by GitHub, and installed the package into an isolated test directory with Windows integration disabled when run with a simulated current version of 0.8.99. The launch check used the already released installer. Selective components and uninstall are tested separately against the new installer.

Windows packaging also requires the native tests and release build in `wallet-ui/desktop/Cargo.toml`. Android uses `tools/build-android.ps1` with the pinned Android NDK. Confirmed synchronization with older WalletSync servers uses the existing status and compact filter commands. Pending data is unavailable unless the endpoint supports the new commands and the configured trust policy is satisfied.

## Payment details and startup in 0.9.20

Opening a payment fetches its signing address on demand. Public and Trusted wallets match a confirmed transaction to their scanned history and verify the block commitment and the transaction signatures. Pending payments use the signed local outbox or a current pending feed with the same source threshold as the balance. An address identifies a signer, not a person. A payment can have several signers. The lookup does not change the balance or authorize a spend.

Save an address from Send. The recipient list is shared by wallets in this installation on the same network. Each entry contains a validated address and a display name. These labels and addresses are local settings in plaintext, outside the encrypted wallet backup. The app hides the list on lock. Renaming cannot change the underlying address. Always review the complete destination before authorizing.

A fresh locked foreground session with an encrypted header checkpoint reports **Unlock to resume**. It has no authenticated checkpoint height yet. Unlocking opens and validates the checkpoint, checks the current chain and resumes scanning. An existing in-memory scan can continue when locked. Explicit background jobs can scan independently of the foreground display.

## Cached balances and verified headers

The wallet saves its last successfully synchronized balance with the chain height and time. It can show that balance after password verification while offline or catching up. The display labels the balance and leaves the pending amount unavailable until a live update. Reviewing and signing a payment still use the existing live wallet checks.

The initial wallet refresh checks up to 16 headers per source and scans up to eight blocks. Continued foreground catch-up can check up to 48 headers per source and scan up to 48 blocks in a round, using the same eight-filter page and request limits. Connected sessions are reused while looking for additional sources. The wallet waits for changes on the source serving the verified tip. Trusted mode uses the configured node. Public mode still requires the existing two-node filter policy. A chain switch rolls back scan progress for displaced blocks, even when a filter source is temporarily unavailable. A live balance, history, pending activity, and payment preparation require the winning peer tip to be verified and fully scanned.

## 0.9.18 catch-up

During catch-up, the wallet can download filters for up to 48 queued headers while checking their proofs. This optimization requires an already scanned tip and a direct extension. Prefetched data is scoped to a single refresh, the authenticated source and the exact block ID. Only the verified winning branch is scanned. Missing pages fall back to normal requests. Public mode still requires two matching sources or a full body check on disagreement. The scan keeps the eight-filter request limit and validates every matched body.

On Windows x64 with the same 48-block loopback Regtest workload below, the cold scan took 7,981 ms versus 8,524 ms in 0.9.17. The wallet reached 48 verified and scanned blocks in 7,487 ms, with a third round confirming readiness. Checkpoint reopening took 20 ms. A separate two-wallet run took 7,353 ms. These are single runs with new synthetic blocks and are sensitive to machine load. The two-wallet result showed no speed improvement. A phone may take longer, especially after Android terminates the process and the locked scan can no longer use its in-memory state. Unlocking allows the wallet to authenticate its encrypted checkpoint.

## 0.9.17 catch-up and payment regression

Two filter sources can respond concurrently. The wallet counts distinct identities and applies filters in block order. In a single refresh, a background scan can reuse a decoded, agreed filter for the exact same verified block. Each wallet still checks its own matches and verifies the corresponding block bodies. Conflicting filters require a full body check. The temporary filter set ends with that refresh. Desktop verification reuses the second proof worker's scratch allocation across catch-up pages and releases it at the tip. Mobile uses the single-verifier memory budget.

Run `cargo test --release --locked --test clients measure_wallet_catchup -- --exact --ignored --nocapture` for the loopback Windows x64 Regtest measurement. Each sample mined 48 blocks and independently checked the expected balance. The baseline took 9,011 ms from a cold start and 25 ms on reopening. The new scan took 8,524 ms cold and 34 ms on reopening. The cold scan reached height 48 in the second round, with a third round confirming readiness. Standalone verification took 4,672 ms. Scanning all 48 matching rewards took 3,683 ms and scanning an empty address took 2,160 ms. A separate two-wallet run took 7,286 ms. These are individual observations with different synthetic blocks. They cannot predict the duration of a larger or remote sync.

Run the serial client suite above for the standalone Miner regression. The original candidate omitted a pending payment even with a non-empty template. The updated test submits 1.25 and 0.75 CRN from separate mature outputs, reopens the wallet, checks reservations and times, then verifies both payments, the 1,500-grain combined fee, the recipient balance and the chain switch. The authorized connection test also checks two independent payments and the cached reserved balance after restart.

The catch-up regression in `tests/clients.rs` checks that a trusted wallet reaches 16 verified headers and 8 scanned blocks on its first refresh before the peer tip. Public mode verifies 16 headers and scans zero blocks with one source and advances its first scan batch when two nodes are available. It checks that partial refreshes withhold the live wallet view, then verifies the final balance and payment confirmation.

The balance, header, and scan files use authenticated encryption with a dedicated key derived from the wallet. File authentication covers the network genesis, wallet identifier, and record type. The wallet keeps a bounded checkpoint of up to 64 MiB of active headers. Loading the header checkpoint checks ancestry and difficulty and reconstructs chain work. The wallet verifies the proof of work on every new header. A large header response stays in memory across verification rounds, so each peer can serve a page once.

The versioned scan checkpoint stores up to 64 MiB of active scan state, including scanned block hashes, unspent coins, confirmed history, and the undo data required to roll back displaced blocks. It is specific to the wallet owner and scan policy. A trusted scan also binds to the authenticated node identity. Public-mode checkpoints therefore cannot inherit results from a trusted-node scan. After reopening, the wallet waits until the verified chain covers the checkpoint or header catch-up finishes, rewinds displaced entries to the common ancestor, and scans forward. The usual live-balance and payment checks still apply. The checkpoint never supplies peer trust, proof-of-work, pending transactions, or spend authorization.

First progress and the first completed scan are saved promptly. During continued progress, writes are spaced at least 15 seconds apart, with a final save when the wallet locks, switches context, or closes normally. An interrupted process may repeat work performed since the last committed write. Missing, invalid, incompatible, or oversized scan files fall back to scanning from genesis. Slow or unavailable storage leaves the active in-memory scan usable. Wallet backups remain sufficient to recover funds. The scan cache is replaceable local data.

On clean lock or exit, a fully scanned wallet saves the current verified header checkpoint when its height or block ID has changed. This includes ordinary extensions between periodic saves. A lower-work branch observed during a node rebuild cannot overwrite that checkpoint.

## Sync all saved wallets

The **Sync all saved wallets** switch under Settings → Synchronization defaults to on for new and existing workspaces. Its value is saved per network. Public and Trusted connections scan known wallet addresses on the current network. Mobile clients also honor this setting during scheduled background scans. Authorized connections use the existing selected-wallet service to avoid sending other wallet addresses to a remote operator.

The selected wallet has priority. During catch-up, the client rotates through other wallets one filter page at a time on the verified prefix. All use the same header chain, sessions, proof checks and filter agreement policy. The client checks the known address against the wallet file reference. Missing, replaced or unrecognized wallets are skipped until the catalog can authenticate them. A missing block for one wallet leaves its scan incomplete while the others continue.

Each inactive wallet has separate, in-memory scan progress. The app keeps its balance, signing keys and payment state private. Switching wallets requires authentication and a fresh node check. Encrypted checkpoints are written only for the unlocked wallet. Closing the app discards inactive scans. Turning off the setting releases inactive scans while the chosen wallet continues to synchronize.

Run `cargo test --release --locked --test clients sync_all_wallets_preserves_selection_and_promotes_only_the_matching_scan -- --exact` for the isolated three-wallet regression.

### Wallet catch-up measurements

On non-mobile hosts with at least four logical processors, WalletSync can verify two groups of new headers concurrently. Each group has its own 64 MiB work area. The second is temporary. Header application stays in ancestry order, with the same proof, difficulty, timestamp and cumulative-work checks. Mobile builds and smaller hosts use a single verifier.

Run `cargo test --release --locked --test clients measure_wallet_catchup -- --exact --ignored --nocapture` to measure a fresh disposable Regtest chain. The test mines to at least 48 blocks before timing starts. It checks the balance against the block count and compares cold and reopened wallets. The direct scan timings are separate from the end-to-end wallet timings. The test scans the reward address and then a second address on the same session.

| Windows loopback, 48 blocks | 0.9.13 | Updated source |
| --- | ---: | ---: |
| Header verification | 7,923 ms | 5,027 ms |
| Filters and matched bodies for the reward address | 4,349 ms | 3,690 ms |
| Filters for the second address | 1,847 ms | 2,159 ms |
| First wallet catch-up | 14,417 ms | 12,633 ms |
| Reopen and refresh | 79 ms | 66 ms |

These are individual runs on separate synthetic chains. The second address took longer in the new run. Its session had just processed the reward scan and shared its request budget. The measurements exclude mining and credential entry. Actual catch-up depends on the hardware, connection, available peers and number of matching blocks.

In the isolated Regtest fixture, the wallet returned the last saved balance when it unlocked with the node stopped. A wrong password and a truncated balance file yielded no cached view. The restarted wallet reached the connected node's verified height in the first refresh with an authenticated checkpoint. Damaging its authentication tag restarted verification, which reached height 16 in the first refresh. A partial scan yielded no live wallet view in either case.

Run `RUST_TEST_THREADS=1 cargo test --release --locked --test clients` to repeat the checks. The initial public-wallet fixture timed out while other builds were active. The focused retry with the wait location reported passed.

### Final wallet-cache build

| Command or check | Result |
| --- | --- |
| `cargo fmt --all --check` and `cargo fmt --manifest-path wallet-ui/desktop/Cargo.toml --all --check` | Both passed. |
| `cargo test --release --locked --offline --all-targets --all-features` with `RUST_TEST_THREADS=1` | 55 passed, including the trusted one-node and independent two-node wallet fixtures and five-node reorganization test. |
| `cargo clippy --release --locked --offline --all-targets --all-features -- -D warnings` | Passed. |
| `cargo test --manifest-path wallet-ui/desktop/Cargo.toml --release --locked --offline --bin cairn-wallet-desktop` | 22 passed. The optional Activity render measurement was ignored by its existing annotation. |
| `cargo build --manifest-path wallet-ui/desktop/Cargo.toml --release --locked --offline --bin cairn-wallet-desktop` | Passed. The exact portable executable rendered the wallet and exited cleanly in the synthetic Regtest profile in a 4.4-second smoke check. |
| `tools/build-android.ps1 -Ndk <ndk> -Offline -Destination <artifacts>` and `tools/verify-android.ps1 -Ndk <ndk> -Directory <artifacts> -BundleTool <bundletool.jar>` | 17 live and 17 preview JVM tests passed. Release lint, both architectures, APK signature, 16 KiB alignment, and bundle validation passed. |
| `tools/privacy.ps1 -Path <artifact>` and SHA-256 verification | No privacy findings in the Windows executable, Android APK, or unsigned Android app bundle. All hashes matched their manifests. |

The Windows and Android artifacts have separate `SHA256SUMS` files. The Android APK uses the development signing identity, and the app bundle is unsigned. No physical Android device was detected over USB. The disposable Android 36 software emulator did not finish booting after the host reported a missing hardware acceleration driver, so the APK could not run on it. The iOS client changes were source-only on this Windows host.
