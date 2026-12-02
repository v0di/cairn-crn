# Cairn Wallet on Android and iOS

Cairn uses the shared Rust wallet for TLS connections, balances, activity and local signing. Android uses native views and CameraX. iOS uses SwiftUI and AVFoundation. Encrypted `.wallet` backups import into the matching network.

## Connect to a wallet endpoint

Open a running local node's **Wallet connection details** in desktop Cairn. The dialog shows the advertised wallet endpoint, its network, and the certificate fingerprint. A CLI operator can run `cairn-rust wallet-endpoint info --network regtest --dir PROFILE` to get the same details. `phone info` remains accepted for scripts.

In the wallet app, select the same network and open **Network → Connect to wallet endpoint**. Enter the endpoint and the independently verified fingerprint for a private certificate. For a publicly trusted certificate, leave the fingerprint blank. **Show connection QR** on the operator desktop and **Scan connection QR** in the mobile form can fill the same fields for review. Choose **Connect** to verify TLS and the chain before saving.

On a LAN, use the operator's reachable LAN address. Outside the LAN, use a reachable VPN address or public hostname and the appropriate routing. The wallet endpoint and the peer-to-peer listener have separate ports. Administrative RPC stays on loopback.

### Android USB fallback

Use Android Platform-Tools and an authorized USB-debugging connection to a trusted computer. For a disposable example, configure the node with `--wallet-bind 127.0.0.1:39492 --wallet-advertise 127.0.0.1:39492`. Run `adb -d reverse --no-rebind tcp:39492 tcp:39492` and enter the wallet endpoint or scan its connection QR. Afterward, `adb -d reverse --remove tcp:39492` removes that forwarding rule.

An external endpoint sees the wallet's public queries and reports what it knows about the chain. Transaction signing stays on the wallet device. See [the connection guide](../ADDRESS_CONNECTION.md) for trust and migration details.

## Android build

Use the pinned Rust toolchain, Java 21, Android SDK 36, Build Tools 36.0.0 and NDK r30 `30.0.16248370`. Set `JAVA_HOME`, `ANDROID_HOME` and `CARGO_HOME`, and run from the project:

```powershell
rustup target add aarch64-linux-android x86_64-linux-android
cargo fetch --locked --manifest-path mobile/rust/Cargo.toml
./tools/build-android.ps1 -Ndk 'PATH-TO-ANDROID-NDK' -Offline
./tools/verify-android.ps1 -Ndk 'PATH-TO-ANDROID-NDK' -BundleTool 'PATH-TO-BUNDLETOOL.jar'
```

The debug APK uses `org.cairn.wallet.rustdev`. For an in-place update, use the same debug keystore as the installed APK. Verify the certificate with `apksigner verify --print-certs` before installation. The AAB uses `org.cairn.wallet` and is unsigned. Owner signing and distribution require the corresponding store account and original upload identity. The checksums cover the delivered files.

On a test device or emulator, install the standalone APK and the instrumented test package, then run the test runner. Substitute a serial from `adb devices` for `TEST_SERIAL`.

```powershell
adb -s TEST_SERIAL install -r dist/Cairn-Android-0.4.1/Cairn-Wallet-rustdev.apk
adb -s TEST_SERIAL install -r mobile/android/app/build/outputs/apk/androidTest/debug/app-debug-androidTest.apk
adb -s TEST_SERIAL shell am instrument -w org.cairn.wallet.rustdev.test/androidx.test.runner.AndroidJUnitRunner
```

## iOS build

Use macOS with Xcode and the iOS SDK. The project uses the original production bundle identifier with a distinct development identifier for debugging. From the project root:

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios
cargo fetch --locked --manifest-path mobile/rust/Cargo.toml
xcodebuild -project mobile/ios/Cairn.xcodeproj -scheme Cairn -configuration Debug -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' CODE_SIGNING_ALLOWED=NO build
```

Device builds and distribution require the owner’s Apple signing team. The app declares camera access and local network access, and excludes its key material and connections from OS backups. It uses explicit encrypted wallet export for recovery.
