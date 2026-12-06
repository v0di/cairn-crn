# Cairn application refinement audit

## December 5, 2026 client pass

Baseline source `f57cfea`. This pass covers the Rust desktop and Android clients. The source diff for application changes is within `wallet-ui`. It preserves the existing protocol, node and miner, wallet formats, encrypted local storage, application IDs and configuration formats.

| Area | Finding and change | Evidence |
| --- | --- | --- |
| Desktop Activity | A conditional refresh omitted history, and the client treated the missing tip as a changed tip. This discarded loaded rows and the paging cursor. The client now resets history only when a new authoritative tip arrives. Activity content is clipped to its own row. | Desktop conditional-refresh regression and synthetic Activity captures. |
| Desktop redraw scheduling | The idle shell scheduled a repaint every 250 ms. It now schedules its next refresh and idle-lock deadlines. Worker replies, input and visual feedback still request their own frames. | Inspection of the scheduled wake-up paths and installed-format Windows smoke test. |
| Desktop payment and QR | Fee option rendering cloned all three draft strings just to test equality. It now borrows the fields. Receive and connection details previously encoded their QR and drew a rectangle per dark module on every paint. They now share one nearest-neighbor texture with a four-module quiet zone and clear it with the wallet context. | QR texture lifecycle regression and Receive rendering. |
| Android payment result | A confirmation reply rebuilt the whole screen. Transaction state, count and retry visibility now update in place. Rejected older-context and background replies cannot change the displayed result. | JVM suite and Android lint. Runtime transition inspection requires a usable Android target. |
| Android Activity | Adding pending entries could move the visible transaction because restoration was based on the old row number. The list anchors to the visible transaction ID where available and leaves the list header alone while it contains the active filter. | JVM coverage for insertion, missing rows and stale cursor/tip combinations. |
| Android network and rendering | Foreground polling had a uniform seven-second cadence during inactivity and repeated failures. Relevant views retain that cadence. Inactive views use twenty seconds. Failed connection retries use increasing delays up to fifty-six seconds, with a manual bypass and a reset when context changes. The bottom tab bar releases its layout space while the keyboard is visible. Receive retains at most one QR bitmap and clears it when private wallet state is cleared. | JVM backoff and navigation regressions, lint and release assemble tasks. |
| Desktop test harness | A clean export failed six of eight tests in debug mode as egui rejected discarded pending textures. Headless fixtures now explicitly clear texture deltas after producing shapes. Assertions and production rendering remain in place. | Debug baseline and final test outputs. |

The scheduled desktop idle repaint rate falls from up to four calls per second to one scheduled refresh every three seconds in a static view. That is a count from the scheduler. User input, worker completion and animations may generate additional frames. The QR cache contains at most one public payload on each platform and avoids repeated encoding for the same payload. These facts do not establish Android frame times, startup latency or battery consumption.

The desktop visual fixtures use synthetic wallets and transactions. The device, package and runtime results for this pass are recorded in [VALIDATION_REPORT.md](../VALIDATION_REPORT.md). The earlier reports below describe their original builds.

## November 29, 2026 client pass

Date 2026-11-29. Candidate desktop and Android 0.8.8, Android build 41. The Desktop checkout started from `f8d26cb92aaf6d484ad5c121fe8b70520aaf53ac` with existing worktree changes. The comparison builds were Windows 0.8.7 and Android Preview 0.8.6. Existing wallet files and node profiles were outside the test workloads.

## Review scope and architecture

| Surface | Windows investigation | Android investigation |
| --- | --- | --- |
| Shell, navigation, and privacy | `main.rs`, `dialogs.rs`, and `style.rs` cover the persistent header, sidebar, payment routes, focus, wallet picker, and lock backdrop. | `WalletPane`, `Controls`, `WalletActivity`, and the manifest cover the shared header, safe areas, native Back, bottom tabs, app backgrounding, and rotation. |
| Overview and wallet management | `statement.rs` and `routes.rs` display balances, encrypted wallet choices, backup and removal actions. | `WalletPane`, `Controls`, and `WalletActivity` present balance, setup, backup import/export, selection, lock, and management. |
| Payments and activity | Review and authorization use existing Rust preparation and signing calls. History uses cursor paging, windowed rows and amount masking. | The Activity adapter, filter callback, fee draft, exact amount formatting, review, send, and transaction results were traced through the serialized native bridge. |
| Network, pairing, and recovery | `model.rs`, `routes.rs`, and `operator.rs` own local node actions and process control. The catalog and selected endpoint are separate reads. | `SavedNodeCard`, `Controls`, and `WalletActivity` handle node actions, pairing review, local permission and retry. `QrReader` owns bounded camera analysis. |
| Settings, resources and storage | Existing theme, node/profile, wallet persistence and mining integration were retained. Runtime regression tests use disposable profiles and the previous checksum-verified matching node binary. | Appearance and the tab shell remain shared. Android's secure capture, OS backup exclusion, internal wallet data paths and background lock policy were preserved. |

No consensus, address, monetary, signature or genesis changes are included. Core protocol fields, key envelopes, and storage formats keep their existing definitions. Android embeds the two verified native bridge libraries byte-for-byte from the previous candidate because this change is at the application layer.

## Navigation and shared headers

- **Android shared header, medium usability.** The primary screens used an account header and Network/payment/scanner/setup/details used a separate top bar. Secondary pages gained a second row of back or cancellation buttons. All routes now use one account and connection header from `WalletPane.build`. Page labels remain in the content. Native Back handles the workflow origin. Back from a destination-network wallet form returns to the setup choices before returning to the original network context.
- **Android duplicate actions.** Removed header back/return controls, duplicate setup cancel actions, the transaction detail's second return action, redundant review return, the payment result's duplicate Activity shortcut, and settings links already present in the bottom tabs. Authentication dialogs retain Cancel and Continue locked. The visible network switch and error recovery actions remain.
- **Windows payment navigation.** Review and authorization each had a per-page return button. The persistent payment header now supplies one step-back control. The desktop sidebar cannot return to a preceding payment step, so the focused control remains available. It is disabled during an in-flight operation. When a prepare reply arrives after the user leaves Send, its UI response no longer opens the review over the new page. The committed send result path remains unchanged.
- **Responsive behavior.** Android handles rotation and size configuration changes in the existing activity, keeping the route and non-secret drafts in memory. The app keeps platform insets and keyboard handling. Native file choosers, Android share and permission surfaces, and centered authentication dialogs remain platform or modal exceptions to the ordinary shell. Windows still uses the compact sidebar and independent focusable dialogs.

## Cards and layout

- **Both clients.** The dashboard always shows confirmed, pending, immature, and reserved amounts below the available balance. It has no disclosure control. Card padding and vertical gutters were reduced. Available balance, freshness, connection state and critical warnings remain immediately visible.
- **Wallet cards.** Closed cards show wallet name, current/locked state and the available balance only for the active unlocked wallet. Other wallet balances remain unavailable. Addresses and actions appear after disclosure, and the Android existing authentication and backup routes remain in charge of sensitive operations.
- **Windows saved nodes.** The short card shows name, network, state and current selection. The focused details window holds data directory, disk size, chain information and node actions. The existing independent start/stop, remove confirmation, pairing and selection checks remain in use.
- **Activity.** Windows wide rows show date, direction, amount and status. Identifiers remain available in details and search. Android allocates an explicit right-hand column with auto-sized tabular digits for exact amounts. The prior narrow row could crop a synthetic amount. The detail adds available height and fee. Status and meaningful transaction amounts remain text-accessible with hidden balances respected.

### Spacing pass

- Android uses a 6 dp start margin between adjacent controls. The shared rule is used for Activity filters, the Home payment row, inline appearance choices, wallet-card summaries, and connection and recent-activity labels. The first element keeps its original alignment. Appearance choices stack when width or text scaling makes a row unsuitable. The Preview now uses the real Activity filter component so device geometry can be verified against the current code.
- Windows groups Activity filters, node creation and detail controls, appearance and lock-delay choices, and the mining engine selector on an 8 × 6 logical-pixel grid. Groups wrap within their available width. Focused dialogs use a 19-pixel inset. Control heights, icon treatments and critical status context remain intact. The overview keeps the balance breakdown always visible with a compact inset.
- Screenshots show the fixture data only. No synthetic balances were inserted into the normal wallet.

## Functional and lifecycle findings

| Finding | Severity and reproduction | Outcome |
| --- | --- | --- |
| Stale Windows review | Medium. Start preparing a send, navigate away before the response, then allow it to arrive. | `routes.rs` applies prepare replies only while on the Send details screen. Regression `delayed_payment_review_does_not_change_a_different_screen` exercises both routes. |
| Android Activity search can remount a focused list | Medium. Open Activity and commit search or refresh during a connectivity change. | A debounced query updates the existing adapter and footer, and connectivity refresh updates the shared status line and pending-history message. Repeated input no longer requires replacing the search field. |
| Native wallet session on failed Android switch | Medium. Switch while unlocked, with the destination encrypted file unavailable. The selection could fail after the Java view dropped its address while Rust still owned the old unlocked session. | The existing worker serializes a native lock before select-wallet. Its error still applies to the current context. A context change clears visible and retained wallet state. No encryption routines changed. |
| Deferred mobile work while app stops | Low to medium. Leave the phone app with a pending search or fee debounce, or a dismissed unlock prompt. | Backgrounding removes UI callbacks, releases scanner, closes the prompt and returns its retired route to the public background. Existing authenticated work remains serialized and core close stays behind it. |
| Camera allocation churn and disposal | Performance. An active scanner allocated a new luminance buffer and ZXing reader for each frame. | `QrReader` reuses one bounded buffer and reader per analysis worker, and its executor stops even if a CameraX unbind fails. Android still keeps only the latest frame and caps decoded image dimensions. No sustained camera leak measurement was possible in the separate Preview. |
| Periodic Windows disk metadata reads | Performance. Any status refresh collected the local node catalog and scanned all saved profiles. | `Command::NodeStatus` asks for the catalog only on Network. Other pages still collect the selected node's status. Off-page wallet balance requests were limited to the dashboard, Activity and Send. `status_catalog_is_collected_only_when_requested` compares the responses. |
| Android unconfigured refresh calls | Performance. Periodic refresh called into Rust even when the workspace had no configured endpoint. | Automatic retries skip an unconfigured workspace. Explicit reconnect and selection can still request status. |

The history adapters remain paged and windowed. Loaded history can legitimately grow while a user loads more pages during an unlocked session. Clearing private state releases this retained data. This review did not classify that behavior as a leak or introduce eviction that hides already loaded records.

## Advisory review

OSV reported `RUSTSEC-2026-0620` for locked `curve25519-dalek 4.1.3` on the desktop and Android inventories. The crate's maintainers specify that this version enters the affected AVX-512 backend only with nightly Rust and matching CPU features. The Windows candidate uses Rust stable 1.100.0, and the reused Android arm64 library cannot enter the x86 AVX-512 backend. The previous Android x86_64 bridge was built using the project's pinned stable toolchain. The version-based advisory remains visible in the evidence. Broad Dalek version or toolchain changes were outside this frontend refinement and require consensus compatibility validation. [Upstream report](https://github.com/dalek-cryptography/curve25519-dalek/issues/934)

## Validation and measurements

### Android final build and physical-device check

- Offline Gradle `testLiveDebugUnitTest lintLiveRelease assembleLiveDebug assemblePreviewDebug bundleLiveRelease` passed with 9 JVM tests. `apksigner verify`, 16 KiB `zipalign`, and `bundletool validate` passed. The release APK and bundle contain the same Rust bridge library hashes for arm64 and x86-64 as the previously verified APK.
- The final Preview updated in place on the Samsung Galaxy A05s. Both themes showed the four balance categories immediately without a disclosure button. The prior 0.8.8 preview run verified the shared header and absence of duplicate top return actions on Network, Review and Home. The final device captures include Home, Activity, Network, Review, unlock, and a 320 dp width-constrained Home fixture. The regular wallet installation was not updated.
- Six force-stopped Preview launches per version used the same phone, Light synthetic home, Android `am start -W` and PSS sampled one second after activity startup. Median launch time was 1,296.5 ms before and 1,361.5 ms after, a 65 ms increase in this sample. Median PSS was 64,703.5 KiB before and 64,810 KiB after, a 106.5 KiB increase. The ranges overlap. The final spacing build did not demonstrate a startup or PSS improvement. These measurements do not include Rust wallet initialization, network pairing or real wallet refresh. See `android-baseline-samples.json`, `android-final-samples.json`, `android-balance-layout.json` and `screens/Android-Spaced/`.
- The current Preview included the real Activity filter component. Device accessibility bounds showed equal 17-pixel gaps between All, Sent and Received at full width and 320 dp in both themes. A fresh Home render in both themes still exposed all four balance categories and no toggle. See `android-spacing-layout.json`.
- OSV Maven scan resolved 177 coordinates and reported zero matches. This is advisory-database coverage only. The locked Rust inventory reported the separate Dalek match described above.

### Windows and shared regression verification

- Windows formatting and strict Clippy passed. `cargo test --manifest-path wallet-ui/desktop/Cargo.toml --release --locked --offline --features visual-fixtures -- --include-ignored --test-threads=1` passed 28 tests. Set `CAIRN_ACTIVITY_STRESS=1` to exercise 3,000 paint frames and repeated Overview/Activity transitions with 5,000 synthetic entries. The initial compact-row test run used the old pixel stride and no longer reached the intended row. Using the shared row-height constant retains both the exact Block 5250 assertion and the paint-work bound. The Windows IPC and isolated-node checks cover pairing, running across networks, selection, mining, password-gated wallet compatibility and shutdown.
- `cargo test --release --locked --offline` passed all 37 core tests, including fee policy, parser and signature enforcement, higher-work fork selection, multi-process network recovery, encrypted backup/restore, and interrupted wallet submission.
- The Windows executable and native fixture build both completed. Captured 18 screenshots covering Overview, Activity, Settings, saved wallets, Network and a node detail, Review and Mining. Both themes were captured at 1440 × 900 and narrow Review windows at 480 × 740. The 8-pixel horizontal gap and the always-visible balance categories are also automated regressions.
- Both clients are staged in `dist/Cairn-Wallet-0.8.8`. The package has 732 SHA-256 entries and its privacy scan reported zero findings. The installer checked every entry and performed a disposable install with `-NoShortcut`. The checksum-matched installed executable opened its main window and exited cleanly with a disposable workspace. The already installed Windows shortcut still points to the previous build. The regular Android debug candidate has a different certificate from the phone's previously installed regular build. The Preview was updated in place. The App Bundle remains unsigned.

### Windows measurements

The render microbenchmark used the same local host and 1024 × 720 surface. Each result reports 100 measured frames after 20 warmups. It measures headless Activity painting, including layout, and excludes network and GPU compositing. Lower per-frame shape counts show less paint work for this fixture. Timing variation between runs is material and the result does not establish a consistent latency improvement.

| Loaded rows | Before p50 / p95 ms | After p50 / p95 ms | Before / after painted shapes |
| --- | --- | --- | --- |
| 50 | 0.399 / 0.446 | 0.379 / 0.433 | 109 / 104 |
| 100 | 0.633 / 0.732 | 0.375 / 0.398 | 109 / 104 |
| 1000 | 0.397 / 0.424 | 0.613 / 0.700 | 109 / 104 |

The separate 3,000-frame replay completed on both releases. Peak sampled headless private memory was 8,932 KiB before and 8,092 KiB after. Peak observed handle count was 150 in both runs. This short sample is not a whole-application leak test.

Five interleaved native launches per version used separate empty workspaces. The endpoint for launch time was the appearance of the CAIRN Wallet window. Resource samples were taken 1.25 seconds later. Every measured process closed cleanly.

| Native launch metric | Before | After |
| --- | ---: | ---: |
| Median window appearance | 423 ms | 423 ms |
| Median private memory | 65380 KiB | 65572 KiB |
| Median working set | 110652 KiB | 110764 KiB |
| Median startup processor time | 484 ms | 516 ms |
| Median thread count | 14 | 14 |
| Median handle count | 304 | 304 |

Raw Windows evidence is in `desktop-spacing-tests.log`, `desktop-spacing-benchmark.log`, `desktop-stress-process.csv`, `windows-paired-samples.json`, and `screens/Windows-Spaced/`. Automatic Windows status requests still run at the existing cadence, but off-Network pages make zero saved-catalog scans through that request. Android skips automatic node polls while unconfigured. No end-to-end network byte-rate or battery benchmark was run.

## Remaining coverage

Screens exposed only by authenticated Android live flows were reviewed in source. The production app's screenshot protection and wallet data protections remain active. The test Preview can exercise shared layouts but has no native wallet session. iOS and Linux were outside this two-client task. The lifecycle work was reviewed and exercised within the tests described above. Prolonged physical-device camera, background battery use, end-to-end app-switch races across all Android workflows, screen-reader task completion, all system text scales, and a formal whole-process memory-leak audit remain outside the observed evidence. The measured startup and render timings describe the local runs only.

Evidence is in the Codex workspace at `var/cairn-app-refinement`, separate from the Desktop source tree and the installed wallet.

## Verified installation of the regular Android wallet

After the audit, the standard Android build configuration resolved the same signing certificate as the installed 0.8.6 wallet. Version 0.8.8 build 41 was built with that signer, verified for 16 KiB alignment, and installed in place on the Samsung. The installer kept app data. The installed APK hash matched the rebuilt artifact and Android confirmed that the main wallet activity launched. The compatible APK and installation receipt are in the local evidence directory. The combined distribution package still contains the separately signed debug APK documented above.
