# Rust cutover status

## December 3 engineering review

- The review corrected Android staged wallet recovery, peer error classification, a flaky GPU-supervisor test and missing Android preview-suite CI coverage.
- Proof of work, the 37 million CRN issuance schedule, the five-minute target, genesis identities and wallet formats carry forward.
- See the [engineering report](docs/audit/COMPREHENSIVE_ENGINEERING_2026-12-03.md) for the baseline, harness corrections, workload measurements, release checks and the scope of validation.

## Production engineering audit

- Local synchronization status is available over the CLI, administrative RPC, and TLS wallet connection. Desktop and Android render it with the existing refresh cadence. iOS implements the same status in source.
- Peers share bounded block reservations. An unfulfilled request is released for another peer while a responsive connection continues. The archive measurement compares delivered bytes separately from convergence time.
- Android applies routine status results to visible widgets in place. The shared wallet connection bounds history amounts and rows before they reach client rendering.
- The final Windows core passed 59 tests. The locally staged Linux executable reproduced across two same-host clean builds and passed the offline recovery and disk-full test. Android updated in place and cold-started twice on a physical Samsung. The audit records the limits of platform and long-running validation.
- The first hosted run reported one parallel Ubuntu profile reopen failure and one missing Android verification entry. The follow-up adds explicit profile lease release and a verified Maven metadata checksum. The hosted run and follow-up are in [testing](docs/audit/TEST_REPORT.md).
- See [the audit index](docs/audit/AUDIT_REPORT.md), [test evidence](docs/audit/TEST_REPORT.md), and [distribution](docs/audit/DISTRIBUTION_REPORT.md) for measured results and remaining qualification checks.

## 37 million CRN candidate

- Economic comparison and annual issuance series are recorded in [the monetary policy study](docs/ISSUANCE_37M.md). Mainnet and Testnet keep a 300-second target. The schedule begins at 50 CRN and all three networks have fresh genesis, signing and storage domains.
- Keep prior release binaries and their encrypted wallets for access to old development chains. The candidate uses separate profiles. [Reset and rollback](docs/NETWORK_RESET_37M.md)
- The preceding Windows core passed 51 tests and the candidate passed 55. The candidate scanner uses the current network IDs. New nodes reject older peers and data on all three chains. The replay, workload, install, and migration evidence is in [validation](VALIDATION_REPORT.md).
- Windows and Android have checksum-verified candidate packages. The verified Android APK was fresh-installed on an API 35 Samsung and cold-launched twice. The Linux lab package passed installation, payment, replay, backup restoration and disk-full recovery in a guest, and its CLI matched a clean rebuild byte for byte. iOS is source-only. ThreadSanitizer and the normal Linux advisory gate remain separate qualification items.

## Wallet connection and network header

- Wallet connection details are available to desktop and mobile users. The existing wallet transport, fingerprint checks, QR encoding and local administrative boundary carry forward.
- Desktop shows every locally managed profile as **Local node** with the same stack icon. **Wallet endpoint** has its own wallet icon. Android lists wallet endpoints across networks. The selected node is pinned and filters apply to the remainder of the list.
- Transfer activity uses measured socket bytes and the existing status refresh cadence. See [connection and measurement details](ADDRESS_CONNECTION.md).
- The Windows candidate and Android packages are in `dist/Cairn-Wallet-0.8.8-Network`. The Android test APK uses a different signer from the previous installation. ADB reported no authorized device for this run.

## Desktop external nodes and mobile connection QR

- The Windows wallet can select an external node using the same TLS connection code as Android. Network lists distinguish locally managed profiles from external endpoints. Wallet signing stays in the wallet and operator RPC stays with local profiles.
- The operator can copy the node address and fingerprint using the copy icons or show an optional QR. Android scans into the existing connection form. Connection and trust replacement each require an explicit action.
- Connection settings are committed atomically after verification. Existing encrypted wallets and chain directories use their current formats. See [connection setup](ADDRESS_CONNECTION.md) and [validation](VALIDATION_REPORT.md).
- The verified package is in `dist/Cairn-Wallet-0.8.8-External`. Windows and Android build checks passed. The APK is a test build signed differently from the last verified phone installation. The phone and its data were preserved.

The Cairn Rust implementation includes the node, miner, CLI, desktop wallet, and native Android and iOS wallet source. Rust owns consensus, storage, networking, signing, pairing, and the logic shared by the phone apps. Android and iOS use native platform bindings for their UI and camera. Existing installations and profiles are preserved for verified migration.

- The storage-format 2 upgrade indexes wallet history atomically with UTXOs and the selected chain. A format 1 profile migrates by validated archival export and import to a new directory. The wallet key envelope is unchanged. The migration test replayed the new profile, recovered the same address and checked its balance and chain history.
- The Windows 13-case core suite exercised six-process Regtest recovery, shorter higher-work partition recovery, history after pruning and reorganisation, transfer signing, and TLS phone pairing. The independent phone bridge test, two desktop tests and 30-second parser campaign passed.
- Windows built the Android APK and unsigned AAB for arm64 and x86_64. The initial lint identified incomplete backup rules, and the package check identified unsupported camera-library ABIs. Both were corrected. JVM tests, strict lint, package validation and 16 KiB alignment passed. The device test package built and device instrumentation remains unrun.
- iOS project, shared bridge, source package and CI build definition are present. Source packaging and static-format checks ran on Windows. Xcode build, device behaviour and store distribution are outstanding.
- The evidence index in VALIDATION_REPORT.md records current checks, earlier results, and external qualification gaps.

## M27 Linux CLI packaging

- Added a statically linked Linux x86-64 candidate, an unpack-and-run guide, and a two-node Regtest demo. Its package has a target-specific dependency inventory, licence notices and a checksum manifest. Two clean Windows-hosted cross-builds produced the same Linux executable.
- All five system tests passed against both the Windows build and the already packaged Windows binary. The portable shell demo also passed on Windows against the package and verified the restored receiver's balance at 1 CRN. Linux executables for all four integration suites cross-compiled.
- The exact Linux archive on the Desktop passed all four integration suites in an offline Alpine Linux x86-64 guest. All 13 tests and the two-node demo also passed as a regular user, including the encrypted wallet restore, partition recovery, six-node synchronization and full chain replay.
- The Linux package workflow verifies the archive, starts its CLI, runs the demo and tests the exact unpacked executable. See [Validation](VALIDATION_REPORT.md) for host and runtime scope. See [Release checklist](RELEASE_CHECKLIST.md) for the remaining promotion and launch gates.

## M28 Windows wallet refresh

- Redesigned the native wallet with the original Cairn palette, stone artwork, responsive navigation and separate screens for sending, receiving, history, recovery, and node controls.
- Added visible receiving and expiring phone-pairing QR codes. The new mining panel shows the reward address and block count. The light and dark control uses a sun and smooth crescent. Amount masking covers Overview, Send, and Activity.
- The Windows package includes the bundled Source Sans 3 licence. The validation report separates visual Regtest checks from physical-phone scanning and other platforms.

## M29 Desktop path selection

- The wallet opens system dialogs for existing wallets, new wallet destinations, encrypted backups, and node data folders. Wallet and node paths also accept manual entry.
- All six Windows desktop tests passed, including an encrypted backup saved and restored through the desktop path dispatch. The native preview showed the existing-wallet and new-wallet dialogs.
- The packed Windows desktop executable passed startup and artifact checks. The source and packages can be exported with `tools/install-local.ps1`.

## M30 Desktop action feedback

- Renamed the wallet picker actions to distinguish opening an existing file from selecting where to create or restore a wallet. Added dismissible action, progress, and error notifications above the scrollable content.
- Eight release tests passed, including encrypted backup and recovery, real authenticated Regtest node status, and the notification layout at compact widths. Strict lint and Windows startup checks passed.

## M31 Automatic notification expiry

- Notifications clear themselves after five seconds for successes, eight for informational messages, and twelve for errors. They remain manually dismissible.
- All nine Windows desktop tests, strict lint, startup, and package checks passed.

## M33 Desktop wallet setup

- Existing wallets require password authentication before the desktop shows their address, balances, or activity. The app remembers local wallet paths by network. Selection and restart leave the wallet locked.
- New Wallet chooses the network and file location and confirms a password. Notifications fade out at the bottom without a close control or page reflow.
- Ten Windows desktop tests, strict lint, and isolated Windows startup passed. The updated standalone Windows package is under `dist/Cairn-Wallet-Rust-0.3-wallet-setup-windows-x64`.

## M34 Wallet chooser

- **Your wallet** opens the current network's saved wallet list and shortcuts to browse, create, and restore. Selecting a different saved wallet clears the active wallet view and focuses authentication.
- All eleven desktop tests and strict lint passed. The pointer-event test exercised regular and compact choices.

## M35 Refresh, recovery, and distribution

- Added one bounded wallet balance and history view, foreground phone refresh, desktop background refresh, and semantic status colors. Re-pairing stages a private credential file before replacing the previous pairing.
- Full Windows core and desktop suites passed, and loopback Regtest, Testnet, and Mainnet all mined an actual block and replayed their independent histories. The 60-second seeded campaign completed 12,450,820 attempts. Windows wallet-view median dropped from 31.314 ms to 10.681 ms in the controlled benchmark.
- Preserved protocol 1 monetary parameters. See [Economics](ECONOMICS.md) for the independent cap calculation, alternative schedule and launch evidence needed.
- The exported Desktop project is named `cairn`. It contains the verified Windows CLI and GUI, Linux CLI archive, Android test APK and unsigned bundle, iOS source, supporting documents and checksums. The existing private GitHub main branch carries the Rust source and validation fixes.
- The final packaged Windows system rerun and all 13 packaged Linux integration cases passed. Five nodes completed 24 transfers and replayed their independent profiles. The full-filesystem fault test preserved the existing encrypted wallet and chain database.
- The M35 run had no physical Android device available. Later device installation and pairing results appear under M38.
- The Gradle 8.14.8 rebuild passed strict lint and packaging. The APK and AAB matched the Desktop copies byte for byte using the verified staged Rust libraries.
- All nine hosted jobs passed for source revision `45db4fc`, covering Windows, Linux and macOS core and desktop tests, the Linux package, Android packaging, and an unsigned iOS simulator build. [CI](https://github.com/v0di/cairn-crn/actions/runs/44809842070)

## M36 Android desktop design

- The Android wallet now uses the desktop palette, Source Sans 3, stone artwork, outlined cards, and a compact bottom navigation bar. Receive has an inline QR code and selectable receiving address.
- Balance visibility applies to Overview, Send, and Activity. The design uses the existing wallet setup, pairing, transfer review, and recovery flows.
- Android 0.3.4 passed four JVM tests, strict release lint, APK signature and alignment checks, and Bundletool validation. The APK uses the same Android identity and development signer as 0.3.3, and both packages include the desktop fonts and their licence. [Validation](VALIDATION_REPORT.md)

## M37 Phone access from the desktop

- **Start node** enables the authenticated wallet listener on a local IPv4 address. It tries port 39491, with an available-port fallback. The pairing invitation carries the actual endpoint.
- Thirteen desktop tests passed. A separate integration test used the packaged CLI to start an isolated Regtest node with the preferred port occupied, pair over TLS, read node status, and verify that the phone token could not authorize shutdown.
- The Windows release binary passed an isolated startup check. The assembled package passed its file and checksum checks.

## M38 Android pairing storage

- A live Wi-Fi trace reached the Regtest listener, and the node enrolled phone sessions. Android reported a local operation error when the app tried to persist the connection.
- Android 0.3.5 replaces the pairing file with a synced atomic rename. Wallet creation and restore use Android's no-replace rename to protect existing files.
- Four Rust phone tests passed on serial rerun. Both Android native builds, the JVM tests, strict lint, signature and alignment checks, and Bundletool validation passed. The APK was re-signed with the original development key to permit an in-place upgrade. [Validation](VALIDATION_REPORT.md)
- The existing Android installation was upgraded from 0.3.4 to 0.3.5 using ADB. Android reported version code 10 afterward.
- A fresh desktop invitation paired successfully on the physical Android phone over Wi-Fi. Android displayed the node address and the Regtest node registered a new authenticated session.

## M39 End-to-end verification and app improvements

- The baseline core suite passed across consensus, wallet and phone pairing, six-process discovery and recovery, and a shorter higher-work fork.
- Duplicate block submissions now check the stored byte commitment, including after pruning. Outbound dialing resumes through learned peers from its last position while keeping explicitly configured peers first.
- Desktop mining adds CPU or GPU selection, an in-app stop control and the CLI's 100-block job limit. Password eyes appear in desktop, Android and iOS wallet forms. Release and hardware checks are tracked in the validation report.
- Final Windows core tests passed all 14 cases. Five nodes completed 12 payments and recovered the expected 12 CRN from backup. A separate localhost test cycled 1,500 peer connections with a 32 KiB private-memory sampling range. Windows locally mined and verified a block independently on each of the three configured networks.
- Android 0.3.6 was installed over 0.3.5 on the connected Samsung. A device test uncovered a missing runner in the instrumentation APK. The rebuilt test package passed physical creation, encrypted backup, recovery, refusal to replace an existing wallet, and wrong-network recovery rejection.
- All 16 regular Windows desktop tests passed. The physical NVIDIA MX110 matched the CPU's nonce results across the tested networks and boundaries. The separate loopback desktop test paired over TLS on a fallback port, checked shutdown permissions, and mined two CPU blocks.

## Desktop wallet and fragmented balances

- Transfer review checks additional UTXO pages as needed and keeps the largest 128 eligible outputs seen. It excludes node and local wallet reservations before selection and distinguishes an actual shortfall from the single-transaction input limit.
- The desktop redesign uses square cards, stronger status colors, reflowing navigation and transaction cards with block height, confirmations and copyable transaction IDs. The funding explanation stays next to the payment form and follows balance privacy.
- Windows passed 15 core tests, 17 regular desktop tests, the separate GPU and live desktop-node tests, and strict lint. The rebuilt wallet was checked in both themes in a real window, and the new package was copied to the Desktop project with 729 verified payload files.

## Coordinated wallet release 0.3.7

- Android and iOS now use the same funding-limit distinction, financial palette and transaction card details as the desktop update. Funding feedback stays in the form, follows balance visibility and never grants approval to sign.
- The wallet release gate requires desktop, Android and iOS CI and verifies matching phone version metadata. The local export checks the three wallet distributions together.
- Android 0.3.7 passed native builds, strict lint, artifact checks and the isolated recovery test after in-place installation on the Samsung. The iOS source archive was checked locally. GitHub blocked the hosted jobs at its billing gate before allocating a Mac runner.
- All 15 Windows core cases passed, including the updated funding regression over real TLS. The coordinated export verified 1,317 files and put the Android and iOS packages in the Desktop Cairn project.

## Coordinated wallet release 0.3.8

- The Windows, Android and iOS wallet sources use the approved mountain and an ivory, plum and copper palette. Navigation and portfolio cards share the same hierarchy. Session state controls the animated lock confirmation and the visibility of mobile wallet data.
- Android 0.3.8, build 13, was installed in place on the Samsung. The isolated wallet test and the on-device header and navigation layout check passed. The iOS artifact is a reproducible source archive.
- The coordinated version is 0.3.8, build 13. Follow the 0.3.8 entry in VALIDATION_REPORT.md for host-specific checks and package hashes.

## Blue wallet interface 0.3.9

- The native views now use a blue palette and the new mountain. The desktop wallet has a right-hand workspace and split account summary. Mobile has three navigation tabs with a Payments hub. The lock and unlock animations use a rotating key and a hinged shackle.
- Android and iOS release metadata agree on version 0.3.9, build 14. See the validation report for device, Windows, and iOS check results.
# Wallet workspace 0.5.0

Fresh native clients and a shared Rust wallet workspace are staged in [clients](clients/README.md). The existing encrypted wallet and pairing formats are used directly. The candidate uses separate launcher and package commands while desktop startup, Android device behavior, and iOS native compilation are qualified. See the current results in [VALIDATION_REPORT.md](VALIDATION_REPORT.md).

Windows packaging and native startup passed. Android 0.5.0 installed in place with the matching development certificate and passed the isolated on-device wallet test. The iOS source package passed manifest and checksum checks. GitHub blocked the macOS job before assigning a runner. Coordinated default-client promotion is pending.

## Wallet interface 0.6.0

- The Windows and Android interfaces in [wallet-ui](wallet-ui/README.md) use a centered credential form and switch screens when the wallet session changes. The project mountain remains the lock screen mark.
- The shared workspace refreshes a local node's authenticated endpoint after startup or restart. Connection errors distinguish a stopped local node, network mismatch, and an expired phone pairing.
- `mine status` reports the next target and next block's work. [ECONOMICS.md](ECONOMICS.md) records the initial targets and the easiest targets on each network.

## Wallet 0.6.1 distribution candidate

- The app icon comes from the official mountain. Password fields, backup and remove dialogs, and Android wallet and network pickers share the wallet themes. Payment review and the balance retain the CRN unit on narrow layouts.
- An unsuccessful connection check leaves the active saved node selected. Temporarily inadmissible blocks wait until the next sync cycle. Indexed coin reads and block transitions detect owner-index disagreements and report the failure.
- All 25 Windows core tests passed, including the new network and database regressions. The five-node 24-transfer run restored the wallet backup and independently replayed all five profiles. The churn test passed 1,500 connections plus 40 stalled sockets. The 60-second fuzz run processed 1,458,041 inputs. The current builds, screenshots, and package checks are recorded in the validation report after qualification.
- The Windows package and the Android candidate share version 0.6.1. Android strict lint, JVM tests, and the shipped dependency advisory check passed. The upstream Kotlin Gradle plugin advisory is tracked separately in the build graph. Physical Android verification and iOS advancement are open. Use the CLI for node commands and CPU mining. Graphical CPU/GPU mining and node lifecycle controls are available in the separate operator client.
- The Desktop shortcut selects the verified 0.6.1 package. The base source and binary manifest identify revision `9a133856ea141985dc40d3b7c89a3e659ee5ca6e`. Package checksums, the clean-build comparison, the operator tests, and the private CI status are recorded in `VALIDATION_REPORT.md`.

## Wallet 0.6.2

- Windows has compact navigation, a persistent node status and privacy control, a balance breakdown with immature rewards, focused dialogs, and configurable idle lock. The current wallet remains unlocked when selected again.
- The Network page includes local node creation and shutdown, phone pairing, and CPU/GPU mining. A pairing invitation is encoded once and rendered as a cached texture. The network pane preserves last verified information during a disconnect and clears it when the active node changes.
- Windows and Android share solid icons and flat pastel surfaces. Release validation and screenshot evidence are tracked in `VALIDATION_REPORT.md`.
- Activity is identified and searched by transaction ID. Both clients omit counterparty display and the notification inbox. Brief action feedback remains in place.

## Wallet 0.6.3

- The desktop sidebar wallet silhouette is shared by the header, wallet dialogs, and Android wallet controls. The eye uses one centered opening, Activity uses a receipt silhouette, and Copy uses two overlapping sheets.
- The header displays a read-only network name and connection status. Its dot follows connection health. Network changes are made on the Network page.
- The Desktop shortcut selects 0.6.3. The private GitHub source, checksum manifest and native startup verification refer to release revision a6fd1157182120db49460b5495607b33070dbe67.

## Wallet 0.6.4

- The primary Windows and Android wallets use one MIT-licensed Phosphor Fill asset for their interface glyphs. Send and receive use the fat line arrows. The history field that identifies mining rewards selects the cube. The launcher uses the original CAIRN mountain.
- The rendered glyph test covers 16 desktop icons at three control sizes and four display scale factors. The source-to-upstream check covers all 17 desktop and Android glyph names. The isolated Regtest operator test passed.
- Android builds and artifact checks passed. The updated test APK matches the 0.6.3 signing certificate. Device testing and installation remain pending while the phone is offline.
- The Desktop shortcut launches 0.6.4. The private branch and artifact manifest identify revision 5a8c9136acab0276b63d038c4d63e1b66a179888. The smoke test opened an isolated profile and closed the wallet cleanly.

## Wallet 0.6.5

- The Windows wallet has separate Network and Mining pages. The six local-profile actions are create, choose, select, configure and start, stop, and remove. The wallet issues Android invitations on the selected running local node. Desktop QR import was removed.
- The app displays saved node state, centers form hints, and covers the wallet with an opaque unlock dialog. The Windows build uses the GUI subsystem. The Android build has the updated Phosphor icons.
- The two user-run Cairn nodes found at the start of this work, one on Testnet and one on Regtest, both exited on authenticated shutdown. Subsequent tests used disposable profiles.
- The signed Android 0.6.5 test APK matches the previous signing certificate. ADB saw no authorized physical phone during installation checks.
- The Desktop shortcut points to the verified 0.6.5 release. Superseded builds and checkpoints were moved out of dist into local archives. There were no running Cairn nodes after the final Windows process check.
- The current Linux CLI archive passed two same-host builds and the offline VM recovery and disk-full checks. Dist retains only the current wallet release and that Linux archive with its checksum.

## Wallet 0.6.7 saved nodes

- **Choose local profile** registers an existing running or stopped profile. The saved node card shows its network, state, folder, and available storage details. Opening it shows additional metadata and live details when available.
- Network lists all saved nodes together. Saved profiles can start independently across Mainnet, Testnet, and Regtest. **Use this node** verifies and selects the running node and its network. Offline selection is in **Settings → Wallet network**.
- The Desktop shortcut opens the verified 0.6.7 build. The companion Android APK and bundle retain the 0.6.5 build. Windows reported the phone offline during the update check. Windows also held files open in the older Desktop 0.6.5 package, which remains in place.

## Engineering review and 0.6.8 candidate

- The active checklist, findings, run status and platform limitations are in [ENGINEERING_REVIEW.md](ENGINEERING_REVIEW.md). Review scratch outputs are in `var/review-068`.
- The 0.6.7 Windows baseline passed the core and desktop suites. The packaged CLI passed the isolated three-chain start, mine, sync and replay check. The Linux CLI archive passed the Alpine guest recovery and isolated 8 MiB disk-full test.
- A new wallet regression demonstrated that an incorrect password made the next attempt with the existing review expire. The candidate holds the review through failed authentication and consumes it before recording the authorized transaction. Android also clears old payment drafts after node changes and waits for successful file close before reporting a backup saved.
- The primary 0.6.8 candidate is staged under `dist/Cairn-Wallet-0.6.8-rc`. The 738 payload hashes, isolated Windows launch, Android test signature, and Android release bundle passed their checks. The installed wallet and phone app are outside the review test profiles.
- The compatibility desktop launcher now waits for the CLI readiness signal and passes the previously failing occupied-port case. The patched compatibility Android build passed five JVM cases, lint, and packaging. The rescan reduced its 49 build dependency advisory matches to zero with Gradle's checksum verification enabled. Hosted platform jobs could not start due to a GitHub account billing or spending-limit restriction.
- Local suites passed 69 cases across core, desktop, the Rust bridge, and Android JVM. See [review evidence](evidence/review-068-results.json) for timings, fuzz counts, dependency findings, and artifact hashes. Physical phone testing, Linux and macOS desktop runtime testing, and iOS runtime verification remain open.

## Wallet 0.6.9 saved node names

- **Rename** on each Network card edits the saved label for that node. Renaming works for running and stopped nodes independently of the wallet’s selected network.
- The Windows wallet shortcut points to the verified 0.6.9 release in the Desktop Git checkout. The package includes the verified Android 0.6.8 APK and bundle.

## Wallet 0.7.0 continuous mining and block cadence

- Rule changes and independent genesis commitments are specified in FIVE_MINUTE.md. ECONOMICS.md derives the effect of the five-minute schedule on issuance, maturity, capacity, and fees.
- The primary desktop miner owns and joins its worker. It reports mining throughout the app and applies real CPU thread count, GPU adapter, hash-batch budget, pause and template-refresh settings. Core and app builds, release smoke tests, and physical-device availability are tracked separately.
- Build and test output is retained under var/mining-070. Two-minute profiles are separate from the replacement chains. Do not delete unknown or running profiles or any wallet files.

- Windows 0.7.0 and Linux x86-64 CLI installers are in dist with SHA-256 checksums. The Desktop shortcut opens the verified Windows build. Android 0.7.1 fixes the startup crash seen on the Samsung and passed two monitored cold launches after installation.

## Android 0.7.2 pairing and navigation

- Android was updated in place to 0.7.2. The bottom bar provides Home, Activity, Wallets, Network, and Settings across wallet, network, and detail screens. The back control uses the Phosphor Fill left caret.
- Pair by QR opens a separate review with the node address and detected chain. The invitation stays out of editable fields. Paste invitation has the same review. A different chain requires explicit confirmation. Actual pairing still enforces the selected network, pinned TLS identity and invitation expiry.
- Windows 0.7.0 remains the desktop package. Android artifacts and checksums are in dist/Cairn-Android-0.7.2. The phone and current listener shared a subnet. The local listener responded on the host, but the phone timed out. The Windows elevation request was canceled and no firewall rule was added.

## Pairing recovery and wallet navigation

- On Windows and a physical Android API 35 device, the phone reached the home router while TCP to all three Cairn wallet listeners on the PC returned "No route to host". The PC could reach its listeners locally. The router dashboard exposed wired port isolation and Wi-Fi MAC filtering, with both disabled. The precise cause of the failed home Wi-Fi route remains unconfirmed.
- In a separate Regtest profile, the Android phone reached the loopback-only wallet listener through USB forwarding. The test removed its mapping and shut down the disposable node cleanly. No live chain or wallet was used for the test.
- Over the PC's mobile hotspot, the same phone reached all three existing Cairn wallet listeners and a separate Regtest listener over Wi-Fi. The existing nodes kept their settings and remained reachable on their original endpoints via the hotspot.
- The Android app keeps the existing wallet network and selection during an unsuccessful cross-network pairing. Home, Activity, Wallets, Network and Settings open without unlocking. Private wallet data and payment actions remain behind the unlock screen. The pairing review shows the certificate fingerprint inline.
- Windows also permits navigation at startup and after auto-lock. Private screens provide an Unlock action. Back and Forward use the same Phosphor Fill triangle as Android.
- The desktop requests the invitation from the running local node whose card was clicked, including nodes on another chain. The QR panel displays that node's actual endpoint. Repeat invitations retain the same target without switching the desktop wallet.
- The invitation format, certificate verification, listening ports, storage versions and consensus rules are unchanged. Android arm64 and x86_64 share the updated Rust connection diagnostics. Build and test evidence is in var/pairing-075.

## Hotspot stability and wallet controls

- The core phone client now carries a TLS handshake through short socket read timeouts within its eight-second deadline. Android shows Reconnecting during the first transient failure after a verified connection and checks again while Network is open, preserving its scroll position. Pairing and request authentication remain required, and no application request is retried by the new handshake loop.
- Desktop wallet 0.7.2 and Android wallet 0.7.6 use an unframed balance visibility button. Header network text has no dropdown arrow. The iOS edit is source-only on this Windows host.
- Core, desktop, Android, and the Rust mobile bridge passed their local regression suites. The validation record documents the reproduction, concurrency stress, dependency findings, and platform limits. Raw logs and release evidence are under var/stability-076.
- The physical hotspot follow-up needs an authorized phone. The Linux GNU ThreadSanitizer suite remains pending a compatible runner.

## GPU process isolation and offline wallet review

- Desktop 0.7.3 supervises GPU discovery and mining in a separate process. It times out failed requests, stops the helper when mining is canceled, and checks every reported nonce in the wallet process before submission.
- Desktop and Android 0.7.7 use gently rounded controls and cards, filled actions, text navigation, and a centered unlock prompt. The desktop paints a frosted view of the app layout while the prompt is open. Android blurs the locked page on Android 12 and later. The iOS source uses a centered overlay.
- Clients read the last authenticated balance and recent activity snapshot after wallet unlock. The display marks the snapshot as cached. The optional snapshot is scoped by network and wallet, and a missing or damaged snapshot leaves wallet files and syncing usable.
- Verification and release evidence is collected in var/hardware-ui-review. This Windows host cannot run the Linux GNU ThreadSanitizer suite or build the iOS client.

- Verified release files are in dist/Cairn-Wallet-0.7.3. The Open Cairn Wallet shortcut targets the packaged Windows binary. Android 0.7.7 is available as a verified test APK and an unsigned release bundle. ADB found no authorized physical phone.
- The packaged revision is c5bf356. The separate compatibility workspace client compiled after its GPU entry hook was removed. See the validation report for exact commands, observed performance and platform limits.

## Chain height label update

- Windows 0.7.4 and Android 0.7.8 display chain height as text. The verified Windows build is the Desktop shortcut target. The APK and unsigned bundle are in dist/Cairn-Wallet-0.7.4.

## Banking wallet redesign

- Baseline source revision 90cc2691c32eed22799629c424767d2b74106efc and installed Windows wallet 0.7.4. Android baseline package 0.7.8. Previous evidence and user data were preserved.
- Windows and Android 0.8.0 introduce the new balance, payment, Activity, and operator layouts. iOS 0.5.0 uses the same visual system and its existing Rust wallet bridge. Consensus, key envelopes, and public network settings are unchanged.
- Initial desktop screenshots are in var/redesign/first-look. The layout review found and addressed missing compact wallet identity, repeated Network status, and inconsistent header alignment. Android confirmations now update in place, and Activity restores its scroll position on return from a transaction.
- The final source passed 30 core tests, 13 desktop tests, two bridge tests, and five Android JVM tests. Desktop and core strict Clippy, Android strict lint, APK and AAB verification, and the iOS source archive checks passed. See the validation report for an inventory of the 24 desktop fixture images and the individual results.
- dist/Cairn-Wallet-0.8.0 contains the verified Windows and Android build. The Open Cairn Wallet shortcut targets the packaged binary. The iOS 0.5.0 source archive and SHA-256 are in dist.
- The source revision is f2aa8776fb44965170571ea67f62752097311000 on the private wallet-interface-0.6.0 branch. Android device and iOS runtime checks remain open. The Windows host has no Apple SDK, and Android software emulation did not boot. ADB reported zero authorized physical devices.

## Focused wallet states and hover

- Wallet locked and Unlock wallet are now separate centered prompts on Windows, Android, and iOS. The real page behind each prompt is blurred after private state is cleared. Users can dismiss the prompt and continue with public views.
- Pointer hover highlights the fill on desktop buttons, navigation, toolbar actions, transaction rows, node cards, and relevant input controls. The mobile button palettes also react to hover or press.
- First Windows renders show both prompts in light and dark at wide and narrow sizes. The paired 0.8.1 release and iOS 0.5.1 source archive use the same wallet format and node interfaces. Local verification evidence is under var/focus-dialogs.
- The final Windows captures verify both prompts are centered to within half a pixel. The renderer comparison and automated tests verify that mouse hover changes button fill. The 15 desktop, 30 core and five Android JVM tests passed.
- The verified Windows and Android package is in dist/Cairn-Wallet-0.8.1. The desktop shortcut points to it. The Android APK and unsigned AAB passed package verification. Android device execution remains open, and the iOS 0.5.1 archive contains source for an Apple build environment.

## Pending activity and fee selection

- Shut down the two older Mainnet processes and one older Testnet process through their authenticated shutdown commands.
- Activity refreshes on entry. New nodes return pending rows with every page, and the wallet reports when the selected legacy node cannot show incoming pending transfers.
- Send displays estimated CRN fees during selection using the real draft where available. Incomplete drafts use a labeled one-input example. Review still calculates and checks the exact fee.
- Windows and Android are versioned 0.8.3, and iOS source is versioned 0.5.3. Build and test evidence is under var/activity-fees-083.
- The verified package is in dist/Cairn-Wallet-0.8.3. The Windows shortcut targets it. See VALIDATION_REPORT.md for test and platform scope.

## Android 0.8.4 saved nodes and connection feedback

- Saved nodes start as compact cards. Tap a card to reveal its connection test and management actions. Connection tests run without rebuilding the page. Progress, success, and errors appear in a panel fixed above the tab bar.
- Android 0.8.4 build 38 is packaged in dist/Cairn-Android-0.8.4. Five Android JVM tests, release lint, ten Rust phone integration tests, and APK and bundle verification passed.
- Phone work is paused at the owner's request. A physical Android screenshot confirmed the collapsed list with synthetic data. The phone fixture's scroll and pinned-error assertions still need a complete run. Installation of the live 0.8.4 update is pending.
- On reconnect, run var/android-network-084/test-phone-fixture.ps1 against the isolated preview. After it passes, install the verified live APK in place and check version 0.8.4 build 38 and a stable launch. See VALIDATION_REPORT.md for the evidence and exact commands.

## Production hardening review, 2026-11-27

- The audit baseline and active checklist are in AUDIT_2026-11-27.md. The starting branch and existing fee-market and client work were preserved. Node and wallet testing uses disposable loopback profiles.
- The wallet now rejects inconsistent balance arithmetic, duplicate paginated outputs, and aggregates above the issuance cap. Before and after evidence is collected for the change. Package and platform validation proceeds separately.
- Android device testing and the 0.8.4 installation remain paused. The existing Desktop shortcut and installed client are outside the audit test profiles.

The later audit rebuilt a local Android 0.8.4 test APK with the wallet balance fixes and confirmed the signer matches the earlier package. When phone work resumes, use the audited artifact identified in AUDIT_2026-11-27.md after completing the isolated Network scroll and notification check. Current desktop and native core results are in the same audit record.

The local hardening pass produced verified Android test artifacts and a reproducible Linux x86-64 executable, and recorded all remaining platform limits in AUDIT_2026-11-27.md. Continue the physical Android update from the audited APK after the phone reconnects.

## Interruption recovery audit, 2026-11-27

- Reconciled the Desktop working tree at base revision f8d26cb92aaf6d484ad5c121fe8b70520aaf53ac. All 106 audited source and build-input hashes matched. Git object, diff, and transaction-state checks passed. The existing edits were preserved. No interruption-related repair was needed.
- Reran 86 tests across the core and clients, strict lint and formatting where supported, release compilation, dependency resolution, Android package verification, and the exact Linux release in an offline VM. All 23 audit fixture databases passed full replay, as did both stopped legacy profiles and the stopped current Testnet profile. The live Mainnet node stayed online. Its local status and selected tip's body and undo checks passed. Windows held the database lock, so full Mainnet replay was unavailable.
- The phone walkthrough and 0.8.4 installation remain paused. See VALIDATION_REPORT.md for recovery evidence, local coverage, and other platform limits.

## Android 0.8.4 installed, 2026-11-28

- The physical Android walkthrough passed. Saved nodes start collapsed, their options open on tap, and a connection failure stays fixed above the tab bar while the list retains its position. The isolated preview passed in light and narrow dark layouts.
- Installed the audited 0.8.4 build 38 APK over 0.8.3 build 37 on the connected Samsung. Android preserved the app data directories and the updated wallet launched and stayed open. The phone update is complete.

## Activity performance and saved nodes, 2026-11-28

- Windows and Android 0.8.5 load older Activity entries near the bottom and keep pages already fetched for the current chain tip. Windows lays out visible rows. Android recycles row views, retains the list through ordinary status refreshes, and avoids wallet-history requests from Network.
- Selected-node styling separates the card from its actions, and Android's Test connection button is text-only. The regression tests cover duplicate pending entries, stale pages, repeated cursors, and deep scrolling.
- Windows 0.8.5 is installed and the Cairn Wallet Start menu shortcut targets the verified executable. The corresponding Android build 39 is signed and verified. Installation and on-device performance testing are pending while the phone is unavailable. The checked package is in dist/Cairn-Wallet-0.8.5.

## Wallet setup before network switches, 2026-11-28

- Cairn 0.8.6 checks whether the destination has a saved wallet before switching. Windows offers creation, encrypted backup restoration, and opening an existing wallet file. Android offers creation and encrypted backup restoration.
- The current wallet and network stay selected during setup. Closing the prompt or failing authentication leaves the active selection in place. Cross-network node selection uses the same requirement, and an unavailable destination node leaves the original connection active.
- Windows 0.8.6 is installed with a verified Start menu shortcut. Android build 40 passed verification and is available for device installation. The packaged release is in dist/Cairn-Wallet-0.8.6.


## Windows wallet setup recovery, 2026-11-29

- A saved wallet whose encrypted file was moved or deleted could abort a cross-network node selection before setup opened. Windows 0.8.7 offers saved wallets with files still present, plus creation, restoring an encrypted backup, and opening an existing file.
- A destination wallet is validated before selecting it. Canceling setup or failing to connect leaves the working session in place. The saved node details window also offers **Use this node** when the node is running and available to select.
- Choosing a local profile and creating a node offer wallet setup after saving or starting the node if its network has no available selected wallet. The prompt can be skipped. Saving a wallet from this prompt keeps the active wallet session and does not select the node.
- The isolated missing-file reproduction failed before the change and passed afterward. All 24 final Windows wallet tests and all 37 core tests passed. Windows 0.8.7 is installed. The verified Start menu shortcut opens the build from dist/Cairn-Wallet-0.8.7.

## Desktop and Android application refinement, 2026-11-29

Cairn 0.8.8 refines navigation, compact cards, status refresh and Android lifecycle handling. Both dashboards keep the full balance breakdown visible. Android build 41 passed JVM checks, strict release lint, artifact validation and a synthetic physical-device Preview run. The Windows tests, release packaging and performance evidence are recorded in [the application refinement audit](docs/APP_REFINEMENT_AUDIT_REPORT.md).

## Network stability and wallet refresh audit

The local audit verified a Windows accepted-socket spin, crossed peer sessions, delayed transaction inventory and scheduled wallet refresh latency. Tests and before-and-after evidence are in [the network and wallet audit](docs/NETWORK_WALLET_AUDIT.md). The Windows package passed checksum and launch checks, and both wallet shortcuts were updated. All five running nodes restarted with the audited executable using their existing chain data and listener ports. The audited Android build was installed in place on the Samsung and passed a launch smoke test. Phone pairing and UI update latency were not measured in the device check.

## Address-based mobile connections, 2026-12-01

Cairn wallet transport v2 replaces invitations and device tokens with one address form. Mobile clients verify the certificate and selected chain before saving. The desktop shows the node address and fingerprint. Private node identity is retained across restarts. Upgrade the node and phone together and re-add the saved connection once. Chain and wallet formats are preserved. See [connection setup and validation](ADDRESS_CONNECTION.md).

## Network connection actions and icons, 2026-12-02

Desktop Network offers **Connect to a local node**, followed by **Connect to wallet endpoint**. The local chooser offers **Create node** and **Open local profile**. The latter saves the folder for later selection. Android uses the same wallet endpoint label and keeps manual entry and QR scanning in one form. Network cards use color and Phosphor network or lightning symbols for observed connection status. Full and pruned profiles share the **Local node** label.

## Wallet connection header and distribution, 2026-12-02

The desktop header uses the network symbol for a local node and lightning for a wallet endpoint. Android uses lightning for wallet endpoints. Inline copy controls for endpoints and fingerprints accent the symbol on interaction and retain their accessible labels and targets.

## Connection layout refinements, 2026-12-02

The desktop and Android headers share a centered column for the status circle and connection-type icon. Android filters have gaps between controls. Selected saved nodes use a quieter summary tint and a neutral surface for expanded actions. The desktop connection details dialog is narrower and groups its QR and close actions together.
