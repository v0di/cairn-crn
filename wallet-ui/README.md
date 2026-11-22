# CAIRN Wallet 0.6.0 interface

This folder contains the new desktop and Android interfaces. Both use the existing Rust wallet and node implementation. The installed distribution and launch commands still select their current clients while this version is qualified. An iOS build of this interface is outstanding.

## Windows

Use Rust 1.100.0 and the prerequisites in [BUILD.md](../BUILD.md). Run from the repository root.

```powershell
cargo build --locked --release --manifest-path wallet-ui/desktop/Cargo.toml
cargo run --locked --release --manifest-path wallet-ui/desktop/Cargo.toml
```

Use `-- --data-dir "C:\path\to\an\isolated\profile"` for a separate profile. The normal launch uses the existing encrypted wallet data location.

## Android

Use JDK 21, Android SDK 36, and the Rust bridge compiled for both supported Android ABIs. Set `CAIRN_ANDROID_LIBS` to the folder containing the ARM64 and x86-64 libraries. The repository's [Android tooling](../tools/build-android.ps1) builds the native library.

```powershell
./mobile/android/gradlew.bat -p wallet-ui/android assembleLiveDebug lintLiveRelease
./mobile/android/gradlew.bat -p wallet-ui/android assemblePreviewDebug
```

The preview flavor has a separate app ID. Its launcher shows synthetic data without opening any wallet. The live package retains the installed wallet's application ID and Android no-backup storage path. An in-place update needs the original signer.

## Visual fixtures

The desktop fixture uses the app's own renderer. Normal builds omit the fixture screens and balances.

```powershell
cargo run --release --locked --features visual-fixtures --manifest-path wallet-ui/desktop/Cargo.toml -- --fixture overview light 1440 900 overview-light.png
```

Use `overview`, `review`, or `locked` as the desktop screen. Choose `light` or `dark`. The Android preview uses `home`, `review`, or `locked` as the `screen` extra. Set the `theme` extra to `light` or `dark`. Its optional integer `width` extra limits the layout width in dp.

See [DESIGN.md](DESIGN.md) for the visual system and [asset notices](assets/NOTICES.md) for the official mountain and fonts.

## Connecting to Testnet

Selecting Testnet opens its own wallet and saved nodes. Desktop users can select the data folder of an existing Testnet node. Start that node if it is stopped, then select **Reconnect** to refresh immediately. Android uses a Testnet wallet pairing invitation. A Testnet P2P address can connect full nodes, while wallet access uses the authenticated pairing service.
