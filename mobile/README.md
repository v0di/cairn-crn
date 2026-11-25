# Cairn Wallet on Android and iOS

The wallet uses the common Rust client for TLS pairing, wallet keys, balances, activity and signing. Android uses native views and CameraX, and iOS uses SwiftUI and AVFoundation. Both have manual entry and QR entry for invitations and recipients. An existing encrypted `.wallet` backup imports into a new wallet of the matching network. Save and validate that backup on the old app before moving any live profile. The test packages use a separate development identity.

## Pair over Wi-Fi or mobile data

For Wi-Fi pairing, connect both devices to the same local network. In desktop Cairn, select the network and node data folder, then choose **Node & mining → Start node**. The app enables the wallet listener automatically and uses a configured local IPv4 address or the address selected by the system’s IPv4 route. It tries port 39491 first and can fall back to an available port. The pairing QR contains the actual port.

If the computer has no usable local IPv4 address, the wallet listener uses loopback. Connect to a local network and restart the node to pair over Wi-Fi. If the selected profile already has a running node with phone access disabled, stop it cleanly and restart it from the app.

To launch from the CLI with a specific address, substitute the computer’s actual LAN IP for `LAN_IP`.

```powershell
.\cairn-rust.exe node start --network regtest --dir var/rust2-regtest --allow-local --wallet-bind LAN_IP:39491 --wallet-advertise LAN_IP:39491
```

Open the same node profile in the desktop app and select **Connect my phone**. In the phone wallet, select the same network and choose **Network → Pair by QR**. Review the address and network before pressing **Pair**. The invitation is private and expires after five minutes. For manual entry, save an invitation on the same trusted computer, and transfer it through a private channel.

```powershell
.\cairn-rust.exe phone invite --network regtest --dir var/rust2-regtest --out var/phone-invitation.token
.\cairn-rust.exe phone devices --network regtest --dir var/rust2-regtest
.\cairn-rust.exe phone revoke --network regtest --dir var/rust2-regtest --id DEVICE_ID
```

### Android USB fallback

When local Wi-Fi blocks device-to-device traffic, Android can reach a loopback-only node through a USB cable. This requires Android Platform-Tools and an authorized USB-debugging connection to a trusted computer. Choose a free port, for example 39492. Start the desired local profile with its existing network and storage settings, using the following wallet listener and advertised address:

    --wallet-bind 127.0.0.1:39492 --wallet-advertise 127.0.0.1:39492

A running profile needs a clean shutdown before changing its listener. After starting it, connect the phone by USB and run:

    adb -d reverse --no-rebind tcp:39492 tcp:39492

Use **Pair my phone** on that node’s desktop card and scan the QR in Android. The normal TLS identity and invitation checks still apply. Keep the cable connected while using this route. To remove the forwarding rule, run:

    adb -d reverse --remove tcp:39492

[Android USB port forwarding](https://developer.android.com/develop/ui/views/layout/webapps/access-local-server)

### Pair beyond the local network

With a public hostname, advertise that exact name and a reachable TLS port. Both the listening port at the node and the advertised port may be configured to suit local routing. P2P and wallet endpoints use separate ports. The local administrative endpoint remains loopback-only. Operators manage DNS, firewall rules, and port forwarding separately. The wallet listener generates a certificate for the running node, and the phone trusts it through the invitation.

Moving the node, changing the name or restarting the phone listener may require a fresh invitation. Keys stay in the wallet. The paired node sees queried addresses and signed transactions, and it can affect the balance or confirmation status it reports. The phone checks hash-committed input amounts before signing. It delegates chain selection to the paired node.

## Android build

Wallet release 0.4.1 opens to an account home with a spendable balance, action shortcuts and a funds breakdown. Select Send CRN, Receive CRN, Activity or Wallet settings directly from Home. The bottom Shortcuts button opens quick actions, including Wallet overview, from every screen. Pair a node and manage backups in Wallet settings. The account card has separate light and dark palettes. A saved wallet starts locked on each app launch. Unlock on Overview with the wallet password. Choose Settings → Wallet security → Lock wallet to close the session and hide its address, balances and activity. Lock and unlock show a 560 ms animation with a turning key and hinged shackle. Android and iOS respect reduced-motion settings. The payment form shows the single-payment limit when a transfer needs more inputs than one transaction can use. Pairing credentials and encrypted wallets use atomic storage. Install the Android APK over the existing Cairn app to retain the wallet and pairing. Use a fresh desktop invitation when pairing again.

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
