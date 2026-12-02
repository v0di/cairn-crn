# Cairn wallet discovery and selection review

## Scope and decisions

- The active clients are the Rust desktop wallet in `wallet-ui/desktop` and the Android wallet in `wallet-ui/android`. Both use `Workspace` in `src/wallet_client.rs`. The existing workspace was copied with its in-progress source edits before making changes.
- Desktop and Android share bounded, non-recursive discovery of local encrypted `.wallet` files for the current network. Cairn reads the envelope's public metadata for discovery. Unlock and authenticated backup still decrypt and verify the envelope. An address in the catalog is public metadata. Treat an imported file as verified only after unlocking it with its password.
- The directory preference is per network. Default discovery also recognizes previously registered wallet files at their original paths. Picking a custom directory leaves those files in place and limits discovery to the chosen directory. Display names are indexed by public address and do not modify the envelope. The older workspace preference reader may reject metadata written by the new clients. The encrypted wallet format is compatible.
- Both clients show compact rows with the complete address available through Copy. The Android row wraps its management actions at narrow sizes or enlarged text. Android supports app-private storage, its app-scoped external folder, and existing local paths it can access. Document providers continue to work for backup import and export. This change does not implement a document-provider-backed wallet directory.
- Deletion verifies the chosen address, file reference, and password. Cooperating app instances serialize file operations and reject stale metadata revisions. After unload, a same-directory rename isolates the candidate before unlinking. Cairn rechecks the encrypted envelope after the rename. If the process is interrupted, a hidden `.cairn-delete-…` folder may contain the wallet. Keep backups outside the discovery directory. Delete removes the filesystem file and does not promise physical erasure on SSDs or removal from cloud history. The selected directory is a trusted, user-controlled path.

## Regression coverage

`tests/wallet_workspace.rs` covers discovery without decrypting, compatible legacy wallets, invalid wallet files, wrong-network files, names across restart, stable encrypted bytes after rename, locked and unlocked password checks, duplicate restoration, external movement, directory changes, deletion target revalidation, filesystem contention, unrelated file preservation, and restoration after deletion. The Windows test also denies rename using a file handle and checks that the original survives. The desktop network-switch regression exercises a wallet removed from the discovery directory while another wallet remains selectable.

## Verification

The initial Windows wallet-workspace run passed the new discovery test and surfaced an obsolete duplicate-restore expectation in a compatibility test. The fixture now separately exercises duplicate rejection in the original workspace and successful restoration in a fresh one. The first desktop and Android builds identified a folder-picker borrow conflict and an omitted Android node-disclosure field. Both were corrected before rerunning.

The base Desktop revision was `f8d26cb` with existing uncommitted changes. Validation used Windows, Rust 1.100.0, Android NDK 30.0.16248370, SDK 37, Gradle 9.9.2 and JDK 21. The tests used disposable directories and wallets.

| Command or check | Result |
| --- | --- |
| `cargo test --locked --offline --release` | 37 passed, including all 7 wallet workspace tests. A preliminary sandboxed run failed phone tests because loopback connections were unavailable. The complete run with isolated loopback access passed. |
| `cargo clippy --locked --offline --release --all-targets -- -D warnings` | Passed for the shared Rust core. |
| `cargo test --locked --offline --release --manifest-path wallet-ui/desktop/Cargo.toml` | 24 passed in the default suite. Four auxiliary tests are ignored by default. |
| `cargo fmt --all` and `cargo fmt --manifest-path wallet-ui/desktop/Cargo.toml` | Completed. |
| `cargo clippy --locked --offline --release --manifest-path wallet-ui/desktop/Cargo.toml --all-targets -- -D warnings` | Passed for the Windows wallet. |
| `cargo build --locked --offline --release --manifest-path wallet-ui/desktop/Cargo.toml` | Windows desktop executable built. |
| `cairn-wallet-desktop.exe --data-dir <disposable directory>` | The exact collected binary opened its CAIRN Wallet window and closed with exit code 0. The preliminary probe attempted shutdown before the titled window appeared. |
| `tools/build-android.ps1 -Offline -NativeOnly -Ndk <NDK r30 directory>` | Native libraries compiled for `arm64-v8a` and `x86_64`. |
| `wallet-ui/android/gradlew.bat -p wallet-ui/android --offline testLiveDebugUnitTest lintLiveRelease assembleLiveDebug assemblePreviewDebug bundleLiveRelease` | 9 JVM tests passed. Strict lint, two debug APKs and an unsigned release bundle succeeded. Gradle reported dependency tooling deprecations and left some native libraries unstripped. |
| `zipalign -c -P 16 4`, `apksigner verify`, and `bundletool validate` | Both debug APKs passed alignment and signature checks. The release bundle passed structural validation. |

Android device and emulator UI checks remain unverified. ADB found no authorized physical device. The Windows host lacked emulator acceleration and the software emulator stayed offline. No installed wallet or live profile was used for testing.

The local build output is in `wallet-discovery-builds` alongside the isolated source copy and validation logs in the Codex workspace. Its `SHA256SUMS` covers the delivered build files. The Android APKs are debug packages and the bundle is unsigned. Neither installed client was replaced.

## Desktop deployment

The verified local Windows and Android builds were copied to `dist/Cairn-Wallet-0.8.8-Discovery`. All five copied files match the original build checksums. The Windows executable opened and closed cleanly using a disposable profile. Both the project shortcut and the Windows Start menu shortcut now open this build.

## Directory settings, wallet rows, and mining header

The directory network selector now sits immediately below **Wallet directory** in Settings. Desktop and Android route the read, save, and reset operations to the selected network’s workspace. The running workspace stays selected when configuring another network. The Network screen provides the separate live network switch.

Wallet rows reserve the same five action positions on both clients. The order is Lock or Unlock, Copy address, Rename, Backup, and Delete. Delete uses the theme’s red ink. The selected wallet uses the selected background fill. Android keeps the five actions together when they wrap below the wallet name at narrower widths.

The desktop mining strip starts with a fixed-width Stop button, including while the worker is stopping. It shows elapsed session time next to the mining status. The mining worker code and node protocol did not need changes.

| Check | Result |
| --- | --- |
| `cargo fmt --manifest-path wallet-ui/desktop/Cargo.toml` | Completed. |
| `cargo test --locked --offline --release --manifest-path wallet-ui/desktop/Cargo.toml` | 25 passed. Four auxiliary tests are ignored by default. |
| `cargo clippy --locked --offline --release --manifest-path wallet-ui/desktop/Cargo.toml --all-targets -- -D warnings` | Passed. |
| `wallet-ui/android/gradlew.bat -p wallet-ui/android --offline testLiveDebugUnitTest lintLiveRelease assembleLiveDebug bundleLiveRelease` | 9 JVM tests passed, lint passed, and the debug APK and unsigned AAB built. This presentation update uses the previously verified Android Rust libraries. |
| `zipalign -c -P 16 4`, `apksigner verify`, and `bundletool validate` | Debug APK alignment and signature verified. Release bundle structure validated. |

The new Windows regression test reads, saves, reopens, and resets the Mainnet directory while a Regtest wallet is unlocked. It compares the complete active workspace before and after. Android on-device layout and the desktop header during active mining were outside these executed checks.

The Windows release build opened its main window and exited with code 0 using a disposable profile. Both Windows shortcuts point to the verified build in `dist/Cairn-Wallet-0.8.8-Directory-Settings`.
