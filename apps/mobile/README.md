# Cairn Wallet native mobile — 0.3.1

Actual Android Gradle and iOS Xcode projects for the Play Store and App Store, with the same original wallet UI and locally packaged assets. The provisional application ID is **org.cairn.wallet**, version **0.3.1**, build **4**. The Android release bundle needs the owner's upload signature before Play submission. iOS compilation/signing needs macOS/Xcode and an enrolled Apple organization. No store submission or account purchase is performed by this project.

The application can create and back up a wallet offline. Choose its network explicitly. To see balances and send, connect your own matching Cairn node through its HTTPS wallet gateway and one-use pairing code. Receiving addresses work offline. Passwords/private keys stay in the local crypto worker; native code receives only public queries, signed transactions and encrypted backup files. Node-session tokens stay in Android Keystore-protected private storage or the iOS Keychain and never enter JavaScript. Native file pickers export/import the existing CLI-compatible `.wallet` format. Native clipboard/share supports public addresses/transaction IDs only.

## Android builds on Windows

From the project root, with pinned Node26.13.1 and the locked npm dependencies:

```powershell
npm --prefix apps ci --ignore-scripts
./apps/mobile/tools/install-android.ps1
./apps/mobile/tools/build-android.ps1
```

The installer keeps the checksum-verified JDK/SDK/Gradle cache under `var/mobile-toolchain`, reads immutable versions/digests from the committed toolchain locks, and installs required Android SDK licences/packages for development. It changes no global PATH, Windows features or OS trust settings. The build script uses those tools, creates bundled assets/icons, synchronizes Android, compiles, runs JVM tests and strict release lint, then verifies APK/AAB metadata and checksums. The installer also downloads Google bundletool to `var/mobile-toolchain/bundletool.jar` and verifies `bundletool.lock.json`. Signing keys, caches, generated web copies, local SDK properties and outputs are excluded from source releases.

Outputs are under `apps/release/mobile/0.3.1/`:

- `Cairn-Wallet-0.3.1-android-debug.apk`: development-signed installable test build. Do not use it for valuable funds.
- `Cairn-Wallet-0.3.1-android-unsigned.aab`: actual Play bundle, requiring the owner's upload key; it cannot be uploaded unsigned.
- `SHA256SUMS`: measured artifact hashes.

For an upload-signed AAB, set `CAIRN_UPLOAD_KEYSTORE`, `CAIRN_UPLOAD_STORE_PASSWORD`, `CAIRN_UPLOAD_KEY_ALIAS` and `CAIRN_UPLOAD_KEY_PASSWORD` in the build process's protected environment, then run:

```powershell
./apps/mobile/tools/build-android.ps1 -SignedRelease
```

Use a secret manager/CI secrets or secure local prompt; never put passwords in shell history, process arguments, repository files or support logs. The release output is then named `Cairn-Wallet-0.3.1-android-upload.aab`. Preserve your upload key and use Play App Signing according to your owner account's process. The project never generates a production identity or publishes automatically.

Minimum Android is **10/API29**, target/compile **36**, pinned JDK21. Android backup/device transfer is explicitly excluded; uninstalling or clearing app storage can lose the wallet. Export and verify independent backups first. Release builds prevent screenshots; debug builds permit locked-screen captures for development. The app covers task-switcher snapshots and locks its worker on background events. Android's system certificate trust is enforced. The current local setup can generate an opt-in debug APK with a public CA trusted only by Cairn for localhost, without phone-wide CA installation; see ../../SETUP.md. The older0.3.0 release debug APK retains its historical user-CA development policy. No cleartext traffic, invalid-certificate bypass or redirect following is allowed.

## iOS builds on a Mac

Install Xcode26+ with iOS26 SDK or later and select its developer directory. Install the locked npm dependencies, then from the project root:

```sh
sh apps/mobile/tools/build-ios.sh simulator
```

This compiles the actual Xcode project without signing for an iOS simulator. Open `apps/mobile/ios/App/App.xcodeproj` in Xcode to run it on a selected iPhone/iPad simulator or owned test device. The app supports iOS17+. SwiftPM pins the Capacitor release. A Mac build and real iOS device tests were unavailable in the Windows execution environment; supplied source/CI must not be confused with a tested IPA.

For distribution, configure your actual organization team and its certificates/provisioning in the Mac's secure signing environment:

```sh
export CAIRN_APPLE_TEAM_ID=YOUR_ACTUAL_TEAM_ID
sh apps/mobile/tools/build-ios.sh archive
sh apps/mobile/tools/build-ios.sh export
```

The explicit placeholder in this documentation denotes an owner-supplied identifier; no fabricated value is supplied in application configuration. Scripts fail if the team is missing/invalid. Archive/export use the App Store Connect method and do not upload. iOS privacy manifests are supplied; encryption export-compliance review remains required because the wallet includes encryption/signature code. Do not assert an exemption without reviewing your actual distribution. A native cover hides background snapshots; iOS does not provide a general equivalent to Android's screenshot-blocking flag. JavaScript/native-memory erasure during OS suspension cannot be guaranteed.

## Connect to your node

Start a Cairn full node normally. Keep administrative RPC on loopback. Start wallet access with a real TLS certificate; the existing development helper/guide can generate a local test CA. In a native app, enter the **HTTPS root URL**, with no username/password/path/query, and the current one-use code from the node's protected `wallet-access/pairing.json`. For a DNS name, explicitly allow it on the gateway:

```sh
node apps/server.mjs --dir <node-directory> --bind 0.0.0.0 --port 39380 --cert <certificate-file> --key <private-key-file> --host <your-gateway-hostname>
```

Those bracketed arguments are operator-owned inputs, not fabricated deployment. No public gateway is shipped or started. Native pairing uses a separate TLS-only endpoint and a bearer token held by the OS vault. Browser pairing retains its existing origin-checked HttpOnly cookie. Pair codes expire after ten minutes; sessions after eight hours. Restart the gateway for a fresh code. A public review environment and continuing operator availability are external submission requirements.

## Validation and store handoff

```sh
node --test apps/test/*.test.mjs
npm --prefix apps run test:ui
node apps/mobile/tools/verify-artifacts.mjs
node apps/mobile/tools/preflight.mjs <owner-release-config.json> android
node apps/mobile/tools/preflight.mjs <owner-release-config.json> ios
```

The browser native-adapter test exercises the real wallet and TLS gateway with a simulated native boundary. It is **not** Android/iOS device execution or a Keychain/Keystore test. `NativeSmokeTest` is an actual Android instrumentation test for the native WebView bridge and encrypted-key worker; run `:app:connectedDebugAndroidTest` on an isolated emulator. Native picker, task-switching, install/update, backup restoration and signing require physical-device QA before release. See VALIDATION_REPORT.md for what actually ran.

Store handoff lives in `store/`: listing copy, privacy/data-flow draft, review notes, app icons and owner preflight schema. Physical store screenshots must be captured from the final native build. Existing browser/adapter previews are labelled development evidence, not native device screenshots. Supply genuine legal-entity/account details, public support/privacy URLs, registered identifiers, privacy/financial-feature/territory declarations, actual review access and signatures before submission. Review can reject an otherwise valid build; no approval is guaranteed.

Native dependency audit: run Gradle with `--init-script ../tools/runtime-inventory.gradle :app:cairnDependencyInventory` from `apps/mobile/android`, then run `node apps/mobile/tools/native-sbom.mjs --audit` from the root. The current audit deliberately exits1 for retained build-tool findings; see VALIDATION_REPORT.md. Runtime licences and notices are committed beside the native SBOM. Package the complete allowlisted source with `node apps/mobile/tools/package-source.mjs` after final review.

The installer now uses the current Android CLI with metrics disabled and verifies its locked version/digest plus installed package revisions; deprecated SDK compatibility wrappers are not trusted to report success. Optional software-emulator testing is available through tools/run-native-tests.ps1 after installing emulator37.2.13 and system-images/android-36/google_apis/x86_64 revision7. That actual attempt failed to finish booting on this host in600seconds, so native instrumentation remains unexecuted. Prefer a functioning isolated hardware-accelerated emulator or owned test phone for connectedDebugAndroidTest. Do not treat the browser adapter test or failed boot as phone QA.

The complete source tar and iOS project ZIP join APK/AAB files in the release directory. Source extraction is checked against SOURCE_MANIFEST.json. The historical0.3.0 normalized AAB matched a successful clean Git-checkout build byte for byte on this host with shared SDK/tool caches. See evidence/mobile/clean-checkout.json for exact scope.

## Camera QR follow-up

See [QR.md](QR.md) for address scanning and desktop-to-phone QR pairing, the bounded enrollment format, permissions, build/update commands and actual validation limits. Camera access is native-phone only and starts after a scan button is tapped. A scan fills fields for review; it never pairs or pays automatically. The current personalized Android debug build retains app-only localhost CA trust. Reconnect a charged phone and use tools/local-setup/connect-android.ps1 for a known-signer update that preserves the restored wallet.

M15 native qualification: run the full build with --no-configuration-cache -I ../tools/full-inventory.gradle to capture actual detached/test/lint/build resolution. Then from the project root run node apps/mobile/tools/native-sbom.mjs --full-observation and node apps/mobile/tools/native-exposure.mjs. The latter retains every historical match and exits1 even when observed current matches are0; read its complete report, not just the exit code. node apps/mobile/tools/native-sbom.mjs --audit now also requires --full-observation. See M15_READINESS.md for actual coverage, counts and remaining native/toolchain limits.
