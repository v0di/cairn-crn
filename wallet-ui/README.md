# CAIRN Wallet

Windows and Android 0.8.1 and the iOS 0.5.1 client use the five-minute Mainnet and Testnet. See the [network transition](../FIVE_MINUTE.md) for legacy wallets and nodes.

## Windows

Use Rust 1.100.0 and the prerequisites in [BUILD.md](../BUILD.md). GNU builds on Windows also use `windres` from the same MinGW toolchain to embed the app icon. Set `WINDRES` if the tool is outside PATH. Windows MSVC uses the bundled resource directly. Run from the repository root.

```powershell
cargo build --locked --release --manifest-path wallet-ui/desktop/Cargo.toml
cargo run --locked --release --manifest-path wallet-ui/desktop/Cargo.toml
```

Use `-- --data-dir "C:\path\to\an\isolated\profile"` for a separate profile. The normal launch uses the existing encrypted wallet data location.

To launch a node from a source build, place the matching `cairn-rust` executable beside `cairn-wallet-desktop`. In **Network**, choose **Create node**, select the chain and an empty data folder, and set peer, storage, and phone endpoint options as needed. **Choose local profile** reads the network from an existing node folder and adds the profile to Saved nodes. The folder may belong to a running or stopped node. Saving leaves the current node selected and preserves both node processes. The wallet checks the node connection when you select it. **Configure and start** starts a saved profile and restores the settings from its previous desktop launch. Starting a node leaves the wallet network and selection alone. **Use this node** connects to a running node and opens the wallet context for its chain. **Settings → Wallet network** switches the wallet when no node is running. New nodes default to automatic peer and admin ports. Use **Rename** on a saved card to change its label. Click the card for its folder, status, chain details, and the ports recorded at its last desktop launch. For a profile first started outside this release, review the defaults and use the storage settings originally used to open that database.

The node process stays running when the wallet closes. **Stop** issues authenticated shutdown and waits for the database lease. **Remove** also waits before removing the entry. Chain files remain in their data folder. The default peer listener binds to loopback. Each desktop-created node starts a phone listener that prefers a local IPv4 address and port 39491. Advanced settings can specify a listener and advertised address. **Pair my phone** on any running node card generates a QR for that node. It leaves the selected wallet and desktop node unchanged. Desktop wallet connections use local profiles.

A pairing QR contains the wallet listener endpoint, which uses a separate port from peer networking and local administration. If the phone has no route to the PC, first verify device-to-device connectivity on the local network. Changing the pairing code cannot restore a missing route. As an alternative on Windows, connect the phone to the PC’s [mobile hotspot](https://support.microsoft.com/en-us/windows/experience/connectivity-networking/use-your-windows-device-as-a-mobile-hotspot). Try the existing node's fresh QR over the hotspot first. If the advertised address is still unreachable, stop the profile cleanly, then in **Network → Configure and start → Advanced**, bind the phone listener to the PC’s hotspot IPv4 address and leave the advertised address blank. The app uses the bind address for the next QR. A restart invalidates that listener’s previous pairings.

The **Mining** page uses the selected running local node. Choose CPU or GPU, supply a reward address for its network, and set the CPU worker count or GPU adapter, then configure batch size, pause, and template refresh time. Mining continues until stopped, node selection changes, or the app closes. The live strip shows the engine, accepted blocks and hash rate. Hover for elapsed time, templates and stale solutions. GPU discovery and hashing run in a separate process. Windows uses Direct3D 12 for mining. An adapter failure stops its mining job and leaves the wallet open. The Mining page also reports hashes, elapsed time, fetched templates and solutions that did not enter the selected chain. Stop waits for the current operation. A solution already submitted can still be accepted.

## Android

Use JDK 21, Android SDK 37 with Build Tools 36.0.0, and the Rust bridge compiled for both supported Android ABIs. Set `CAIRN_ANDROID_LIBS` to the folder containing the ARM64 and x86-64 libraries. The repository's [Android tooling](../tools/build-android.ps1) builds the native library.

The wallet uses its own Gradle 9.9.2 wrapper with a pinned distribution checksum and Android Gradle Plugin 9.5.2. Its advisory-fixed dependency overrides apply to Gradle's build classpath. [Android Gradle Plugin compatibility](https://developer.android.com/build/releases/agp-9-5-0-release-notes)

On Android 17, pairing with a local node can prompt for local network permission. The Network screen also offers **Allow local network access** for a node whose hostname resolves to a private address. [Android local network permission](https://developer.android.com/privacy-and-security/local-network-permission)

`tools/audit-android.ps1 -WalletUi -Offline -Evidence evidence/wallet-ui-android-dependencies.json` reads the pinned Maven build, test, and runtime graphs with offline Gradle resolution and queries OSV.

```powershell
./wallet-ui/android/gradlew.bat -p wallet-ui/android assembleLiveDebug lintLiveRelease
./wallet-ui/android/gradlew.bat -p wallet-ui/android assemblePreviewDebug
```

After unlocking, the wallet can show its last encrypted snapshot of balances and recent activity while offline. The snapshot records when it was saved. Once the node responds, a live refresh takes its place. Payment preparation and submission require live node data.

Home, Activity, Wallets, Network and Settings remain accessible with a locked wallet. Unlock when you want to view private wallet data or use payments. A pairing review shows the certificate fingerprint directly. Pairing another chain opens that chain only after the node has been verified and the connection has been saved.

The preview flavor has a separate app ID. Its launcher shows synthetic data without opening any wallet. The live package retains the installed wallet's application ID and Android no-backup storage path. An in-place update needs the original signer.

## Visual fixtures

The desktop fixture uses the app's own renderer. Normal builds omit the fixture screens and balances.

```powershell
cargo run --release --locked --features visual-fixtures --manifest-path wallet-ui/desktop/Cargo.toml -- --fixture overview light 1440 900 overview-light.png
```

Use `overview`, `mining`, `review`, `locked`, `password`, `network`, `pairing`, `wallets`, `transaction`, `launch`, or `settings` as the desktop screen. Use `locked` for the lock confirmation state and `unlock` for password entry. The fixture also supports `activity`, `send`, and `receive`. Pass an optional layout scale after the image path, such as `1.25`, `1.5`, or `2`. Choose `light` or `dark`. The Android preview uses `home`, `review`, `locked`, `unlock`, `activity`, or `password` as the `screen` extra. Set the `theme` extra to `light` or `dark`. Its optional integer `width` extra limits the layout width in dp.

See [DESIGN.md](DESIGN.md) for the visual system and [asset notices](assets/NOTICES.md) for the official mountain and fonts.

## Connecting to Testnet

Selecting Testnet opens its own wallet and saved nodes. Desktop users can select the data folder of an existing Testnet node. Start that node if it is stopped, then select **Reconnect** to refresh immediately. Android uses a Testnet wallet pairing invitation. For desktop sync, enter a reachable Testnet P2P endpoint in the node's bootstrap peers. Enable **Allow local peers** when using LAN or loopback peers. A running node with zero peers can serve its local chain while awaiting peers.

## Packaging

Build the regular Windows wallet without `visual-fixtures` and build the Windows node with its locked dependencies. Run `assembleLiveDebug testLiveDebugUnitTest lintLiveRelease bundleLiveRelease` in the Android project. Pass the four build outputs to [package-wallet-ui.ps1](../tools/package-wallet-ui.ps1) using its `WindowsWallet`, `WindowsNode`, `AndroidApk`, and `AndroidBundle` parameters. Keep the locked Cargo dependencies available offline and install the pinned Rust toolchain's `rust-docs` component for the bundled licences. The script scans the payload and records SHA-256 checksums. The Android bundle is unsigned, and the debug APK is a device test artifact.
