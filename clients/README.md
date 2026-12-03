# Cairn Wallet 0.5.0 compatibility workspace

This tree preserves the 0.5.0 workspace clients and their build paths for compatibility checks. The active Windows and Android wallets are in [wallet-ui](../wallet-ui/README.md), and the current iOS source is in [mobile/ios](../mobile/README.md). Wallet files, signing, amount validation, node authentication and ledger validation use the shared Rust core.

## Build and launch

Run these commands from the repository root with Rust 1.100.0 and the platform's ordinary native build tools. Windows GNU setup and Linux prerequisites are in [BUILD.md](../BUILD.md).

```powershell
cargo build --locked --release --manifest-path clients/desktop/Cargo.toml
cargo run --locked --release --manifest-path clients/desktop/Cargo.toml
```

To test without opening your existing wallets, pass an absolute directory that is dedicated to candidate testing. Pick **Regtest** in the network menu.

```powershell
cargo run --locked --release --manifest-path clients/desktop/Cargo.toml -- --data-dir "$PWD\var\workspace-sandbox"
```

On Windows, install JDK 21, Android SDK 36 and NDK 30.0.16248370 as described in [BUILD.md](../BUILD.md). Set `JAVA_HOME` and `ANDROID_HOME`, then run:

```powershell
rustup target add aarch64-linux-android x86_64-linux-android
$env:CAIRN_WORKSPACE_CLIENT = '1'
./tools/build-android.ps1 -Ndk "$env:ANDROID_HOME\ndk\30.0.16248370" -Destination 'dist/Cairn-Workspace-Android'
```

The Android APK uses the development package ID. An in-place upgrade requires the same signing certificate as the installed build. The Play bundle needs release signing. Never uninstall an existing wallet just to resolve a signing mismatch.

On a Mac with Xcode and its simulator SDK:

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios
cargo fetch --locked --manifest-path mobile/rust/Cargo.toml
xcodebuild -project clients/ios/CairnWorkspace.xcodeproj -scheme Cairn -configuration Debug \
  -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' CODE_SIGNING_ALLOWED=NO build
```

## Wallets and nodes

- **Wallets** opens existing Cairn envelopes, creates encrypted wallets, and restores encrypted backups. Choose the envelope's network before import. Desktop can register a wallet from any absolute file path. Mobile imports a protected copy. Wallet removal on the management screen forgets the entry and retains the encrypted wallet file.
- Make an encrypted backup and verify its receiving address by restoring it in an isolated Regtest profile. Keep the encrypted backup and its password available for recovery. Wallet passwords are always entered in the client.
- **Network** pairs with an existing node by an expiring invitation. Compare the address and fingerprint with the node operator's details before accepting. Desktop can also choose a local profile from its folder picker. Choose **Pair my phone** on a local profile with the phone listener running. CLI node startup and the existing `phone invite` command are covered in [the node guide](../README.md) and [the mobile guide](../mobile/README.md).
- **Send** builds an exact-grain review, then authorizes a single transaction with the wallet password. If the node loses contact during submission, check the exact transaction ID. A retry from the outcome screen resends the same signed transaction.
- **Receive** displays the core's wallet address in the chosen network. The wallet currently derives one receiving address. QR codes contain either that address or a node invitation. The protocol has no payment memo or rotation mechanism.

## Validation scope

See [REBUILD.md](REBUILD.md) for delivery and compatibility decisions and [VALIDATION_REPORT.md](../VALIDATION_REPORT.md) for executed checks. The iOS tree includes an unsigned simulator build recipe. App Store distribution requires a successful Mac build, signing, and an Apple developer account. This candidate contains no live wallet, node profile, pairing key, or shipping keystore.
