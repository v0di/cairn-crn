# Appearance and balance privacy update — 2026-11-15

Implemented in the shared desktop/Android/iOS UI:

- Settings → Appearance → Color theme: System, Light, Dark. The non-secret device preference persists independently of wallet backups. System follows OS changes. The external pre-paint loader preserves the existing CSP; restricted storage allows an explicitly reported session-only choice.
- CRN currency spans never split inside the denomination. Phone overview/stat labels occupy a separate line. Long numeric amounts may wrap without truncation or lost precision.
- Mining rewards use original coin-and-spark SVG artwork with a distinct amber badge. The rejected pickaxe was replaced before the installed final build.
- Hide balances covers Send available-balance hints and desktop Send balance summaries. A Send eye control can reveal them. Explicitly entered/MAX payment amounts, fees and confirmation amounts remain visible for review.

## Artifacts and installation

Final portable Windows app: `release/Cairn-Wallet-0.3.1-appearance-final-win32-x64/CairnWallet.exe`, with113-file CHECKSUMS.json. The earlier appearance directory is an intermediate preview.

Private local phone APK: `release/local-appearance/Cairn-Wallet-0.3.1-local-debug.apk`; SHA256 <private-debug-fingerprint>. This build contains personalized app-scoped public CA/LAN settings and must not be published as a generic/store release. It contains no user wallet or private CA key. A signer-checked data-preserving update was installed on the authorized Galaxy A05s/API35. No uninstall, data clearing, wallet signing or payment submission was performed. Wi-Fi mode configured no USB port reverse.

Reopen the desktop wallet through tools/local-setup/Start Wallet.cmd to load the updated assets. The phone update is already installed. iOS assets are synchronized; Xcode compilation/device execution remains untested on Windows.

## Actual validation

Windows / pinned Node26.13.1 / existing isolated Android toolchain and connected Samsung phone. No new dependencies or consensus changes.

Commands from the project root (use var/runtime/node-v26.13.1-win-x64/node.exe for `node`):

- `node --test apps/test/*.test.mjs`:22/22 pass,30.312s; evidence/setup/appearance-unit-tests.log.
- Set PLAYWRIGHT_BROWSERS_PATH to the project's var/playwright-browsers, then `node apps/node_modules/@playwright/test/cli.js test --config apps/playwright.config.mjs --timeout 180000`:6/6 pass,1.8min; evidence/setup/appearance-ui-verified.log. Actual Electron persistence and isolation, real native-adapter TLS/payment, lost replies/reservations, fresh gateway recovery, themes/reload/OS changes/cross-window propagation, QR white background, Send privacy, and geometry at320/360/390/432/768/1440px. Maximum-supply values are explicitly display-only response fixtures, never consensus or issuance evidence.
- `node apps/tools/verify-package.mjs apps/release/Cairn-Wallet-0.3.1-appearance-final-win32-x64`:113 hashes verified, executable launch and authenticated isolated RPC pass; evidence/setup/appearance-desktop-verification.log.
- `tools/local-setup/build-local-android.ps1`:final160 Gradle tasks,35 executed125 up-to-date,2min;10 JVM tests and debug lint pass. Private build log under LocalAppData/CairnWallet/LocalSetup/regtest/android/build.log; public task evidence/setup/appearance-android-final-build.log is PRIVATE because it includes personalized host metadata.
- `tools/local-setup/connect-android.ps1 -Serial <authorized-device>`:installed final APK while preserving app data; evidence/setup/appearance-device-update.log (private host/device metadata).
- Existing Android instrumentation runner with gatewayHost/gatewayPort derived from private build.json:3/3 pass in3.335s, including app-scoped TLS and rejection outside configured hosts, manifest policy and ephemeral native encryption worker; evidence/setup/appearance-device-tests.log. No claim of physical optical theme/camera testing from these smoke tests.
- `node apps/node_modules/@capacitor/cli/bin/capacitor copy ios` from apps:asset synchronization passes; evidence/setup/appearance-ios-final-assets.log. iOS not compiled.
- Changed-source strict ESLint zero warnings, Prettier and node --check pass. Reviewed changed source and tests; internal AI review only.

Screenshots: evidence/apps/appearance-desktop-settings.png, appearance-dark-320.png, appearance-dark-390.png, appearance-dark-1440.png, appearance-dark-receive.png, appearance-dark-private-send.png. These use isolated test wallets, never the user's profile.

Initial failures are retained: wrong balance-vs-utxos layout fixture, racing per-element DOM geometry, consumed shared pairing invitation, and cold-start/KDF5-second waits during simultaneous native compilation. Fixed by selecting the actual response, taking one atomic geometry snapshot, providing an isolated enrollment gateway, and bounded startup/KDF waits. Final assertions and wallet/consensus validation remain enabled.

This scoped update does not complete the older global M12 source archive/review-hash refresh or public-mainnet/store readiness gates. Historical release archives are unchanged; no independent audit, store publication, production signing or unsupported iOS test is claimed.
