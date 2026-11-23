# CAIRN Wallet 0.6.4 interface

This folder contains the desktop and Android interfaces used by the Wallet 0.6.4 package. Both use the existing Rust wallet and node implementation. An iOS build of this interface is outstanding.

## Windows

Use Rust 1.100.0 and the prerequisites in [BUILD.md](../BUILD.md). GNU builds on Windows also use `windres` from the same MinGW toolchain to embed the app icon. Set `WINDRES` if the tool is outside PATH. Windows MSVC uses the bundled resource directly. Run from the repository root.

```powershell
cargo build --locked --release --manifest-path wallet-ui/desktop/Cargo.toml
cargo run --locked --release --manifest-path wallet-ui/desktop/Cargo.toml
```

Use `-- --data-dir "C:\path\to\an\isolated\profile"` for a separate profile. The normal launch uses the existing encrypted wallet data location.

To launch a node from a source build, place the matching `cairn-rust` executable beside `cairn-wallet-desktop`. The wallet's **Network** page starts it as a separate process and waits for its authenticated local API. The process stays running when the wallet closes. **Stop local node** requests shutdown. The default peer listener binds to loopback. Phone access is selected by default and prefers the local IPv4 interface and port 39491, with a free port if 39491 is occupied. The advanced form accepts an explicit phone listener and advertised endpoint.

**Configure mining** accepts a reward address for the selected network and up to 100 blocks in each cancellable job. Both CPU and GPU use the same authenticated local API. The miner sends candidates to the full node for validation.

## Android

Use JDK 21, Android SDK 37 with Build Tools 36.0.0, and the Rust bridge compiled for both supported Android ABIs. Set `CAIRN_ANDROID_LIBS` to the folder containing the ARM64 and x86-64 libraries. The repository's [Android tooling](../tools/build-android.ps1) builds the native library.

The wallet uses its own Gradle 9.9.2 wrapper with a pinned distribution checksum and Android Gradle Plugin 9.5.2. Its advisory-fixed dependency overrides apply to Gradle's build classpath. [Android Gradle Plugin compatibility](https://developer.android.com/build/releases/agp-9-5-0-release-notes)

On Android 17, pairing with a local node can prompt for local network permission. The Network screen also offers **Allow local network access** for a node whose hostname resolves to a private address. [Android local network permission](https://developer.android.com/privacy-and-security/local-network-permission)

`tools/audit-android.ps1 -WalletUi -Offline -Evidence evidence/wallet-ui-android-dependencies.json` reads the pinned Maven build, test, and runtime graphs with offline Gradle resolution and queries OSV.

```powershell
./wallet-ui/android/gradlew.bat -p wallet-ui/android assembleLiveDebug lintLiveRelease
./wallet-ui/android/gradlew.bat -p wallet-ui/android assemblePreviewDebug
```

The preview flavor has a separate app ID. Its launcher shows synthetic data without opening any wallet. The live package retains the installed wallet's application ID and Android no-backup storage path. An in-place update needs the original signer.

## Visual fixtures

The desktop fixture uses the app's own renderer. Normal builds omit the fixture screens and balances.

```powershell
cargo run --release --locked --features visual-fixtures --manifest-path wallet-ui/desktop/Cargo.toml -- --fixture overview light 1440 900 overview-light.png
```

Use `overview`, `review`, `locked`, `password`, `network`, `pairing`, `wallets`, `transaction`, `launch`, or `settings` as the desktop screen. Choose `light` or `dark`. The Android preview uses `home`, `review`, `locked`, or `password` as the `screen` extra. Set the `theme` extra to `light` or `dark`. Its optional integer `width` extra limits the layout width in dp.

See [DESIGN.md](DESIGN.md) for the visual system and [asset notices](assets/NOTICES.md) for the official mountain and fonts.

## Connecting to Testnet

Selecting Testnet opens its own wallet and saved nodes. Desktop users can select the data folder of an existing Testnet node. Start that node if it is stopped, then select **Reconnect** to refresh immediately. Android uses a Testnet wallet pairing invitation. A Testnet P2P address can connect full nodes, while wallet access uses the authenticated pairing service.

## Packaging

Build the regular Windows wallet without `visual-fixtures` and build the Windows node with its locked dependencies. Run `assembleLiveDebug testLiveDebugUnitTest lintLiveRelease bundleLiveRelease` in the Android project. Pass the four build outputs to [package-wallet-ui.ps1](../tools/package-wallet-ui.ps1) using its `WindowsWallet`, `WindowsNode`, `AndroidApk`, and `AndroidBundle` parameters. Keep the locked Cargo dependencies available offline and install the pinned Rust toolchain's `rust-docs` component for the bundled licences. The script scans the payload and records SHA-256 checksums. The Android bundle is unsigned, and the debug APK is a device test artifact.
