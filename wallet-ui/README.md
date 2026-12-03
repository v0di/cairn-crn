# CAIRN Wallet

The Windows and Android candidates and iOS source use the 37 million CRN identities. Mainnet and Testnet retain five-minute targets. See the [network reset record](../docs/NETWORK_RESET_37M.md) for access to older wallets and nodes.

## Windows

Use Rust 1.100.0 and the prerequisites in [BUILD.md](../BUILD.md). GNU builds on Windows also use `windres` from the same MinGW toolchain to embed the app icon. Set `WINDRES` if the tool is outside PATH. Windows MSVC uses the bundled resource directly. Run from the repository root.

```powershell
cargo build --locked --release --manifest-path wallet-ui/desktop/Cargo.toml
cargo run --locked --release --manifest-path wallet-ui/desktop/Cargo.toml
```

Use `-- --data-dir "C:\path\to\an\isolated\profile"` for a separate profile. The normal launch uses the existing encrypted wallet data location.

A saved, locked wallet opens directly to its password prompt. **Continue to Network** keeps the wallet locked and opens the public screens. Use the wallet picker in the header to switch, add, back up, or remove a wallet.

To launch a node from a source build, place the matching `cairn-rust` executable beside `cairn-wallet-desktop`. In **Network → Connect to a local node**, choose **Create node**, select the chain and an empty data folder, and set peer, storage, and wallet endpoint options as needed. **Open local profile** reads the network from an existing node folder and adds the profile to Saved nodes. The folder may belong to a running or stopped node. Saving leaves the current node selected and preserves both node processes. The wallet checks the node connection when you select it. **Configure and start** starts a saved profile and restores the settings from its previous desktop launch. Starting a node leaves the wallet network and selection alone. **Use this node** connects to a running node and opens the wallet context for its chain. **Network → App network** switches chains. If the destination has no saved wallet, Cairn offers **Create wallet** and **Restore from backup** before switching. Existing wallets are discovered in the destination network wallet directory. Closing the prompt keeps the current network and wallet selected. New nodes default to automatic peer and admin ports. Use **Rename** on a saved card to change its label. Click the card for its folder, status, chain details, and the ports recorded at its last desktop launch. For a profile first started outside this release, review the defaults and use the storage settings originally used to open that database.

The node process stays running when the wallet closes. **Stop** issues authenticated shutdown and waits for the database lease. **Remove** also waits before removing the entry. Chain files remain in their data folder. The default peer listener binds to loopback. Each desktop-created node starts a wallet listener that prefers a local IPv4 address and port 39491. Advanced settings can specify a listener and advertised address. **Wallet connection details** on any running node card shows its address and certificate fingerprint. It leaves the selected wallet and desktop node unchanged. Use the copy icons beside those fields, or choose **Show connection QR** to fill a wallet’s connection form.

The desktop and Android wallets can use an external node by its wallet listener port. Select the node network and open **Network → Connect to wallet endpoint**. An external connection requires no local blockchain. Saved nodes are labeled **Local node** or **Wallet endpoint**. Android can scan the optional QR from the same form. Enter the node’s wallet address. For a private or self-signed node, copy the complete certificate fingerprint from the operator. For a node with a publicly trusted certificate, leave the fingerprint blank. Cairn verifies the certificate and network before replacing its active connection.

For mobile data, the endpoint must be reachable from outside your LAN. A private VPN works by binding the wallet listener and advertising the PC’s VPN IP. Keep the admin API bound to loopback. During migration, re-add the node by address once. Ordinary restarts keep the default identity and saved connection. Set a fixed wallet port if mobile clients should reconnect to the same endpoint.

CLI operators can print the address and fingerprint with `cairn-rust phone info --network mainnet --dir PROFILE`. Use `--wallet-tls-cert FULLCHAIN_PEM --wallet-tls-key PRIVATE_KEY_PEM` with the wallet listener options to configure a CA-issued certificate. Restart the node after replacing those files. [Protocol, limits, and migration](../ADDRESS_CONNECTION.md)

## Android

Use JDK 21, Android SDK 37 with Build Tools 36.0.0, and the Rust bridge compiled for both supported Android ABIs. Set `CAIRN_ANDROID_LIBS` to the folder containing the ARM64 and x86-64 libraries. The repository's [Android tooling](../tools/build-android.ps1) builds the native library.

The wallet uses its own Gradle 9.9.3 wrapper with a pinned distribution checksum and Android Gradle Plugin 9.5.3. Its advisory-fixed dependency overrides apply to Gradle's build classpath. [Android Gradle Plugin compatibility](https://developer.android.com/build/releases/agp-9-5-0-release-notes) · [Gradle distribution checksum](https://downloads.gradle.org/distributions/gradle-9.9.3-bin.zip.sha256)

On Android 17, pairing with a local node can prompt for local network permission. The Network screen also offers **Allow local network access** for a node whose hostname resolves to a private address. [Android local network permission](https://developer.android.com/privacy-and-security/local-network-permission)

`tools/audit-android.ps1 -WalletUi -Offline -Evidence evidence/wallet-ui-android-dependencies.json` reads the pinned Maven build, test, and runtime graphs with offline Gradle resolution and queries OSV.

```powershell
./wallet-ui/android/gradlew.bat -p wallet-ui/android assembleLiveDebug lintLiveRelease
./wallet-ui/android/gradlew.bat -p wallet-ui/android assemblePreviewDebug
```

After unlocking, the wallet can show its last encrypted snapshot of balances and recent activity while offline. The snapshot records when it was saved. Once the node responds, a live refresh takes its place. Payment preparation and submission require live node data.

Home, Activity, Wallets, Network and Settings remain accessible with a locked wallet. Unlock when you want to view private wallet data or use payments. When switching to a chain with no saved wallet, choose **Create wallet** or **Restore wallet** first. Cancel keeps the current network selected. Select the matching chain before adding a node.

The preview flavor has a separate app ID. Its launcher shows synthetic data without opening any wallet. The live package retains the installed wallet's application ID and Android no-backup storage path. An in-place update needs the original signer.

## Visual fixtures

The desktop fixture uses the app's own renderer. Normal builds omit the fixture screens and balances.

```powershell
cargo run --release --locked --features visual-fixtures --manifest-path wallet-ui/desktop/Cargo.toml -- --fixture overview light 1440 900 overview-light.png
```

Use `overview`, `mining`, `review`, `unlock`, `password`, `network`, `pairing`, `wallets`, `transaction`, `launch`, or `settings` as the desktop screen. The `locked` fixture also opens password entry. The fixture also supports `activity`, `send`, `receive`, and `network-wallet-setup`. Pass an optional layout scale after the image path, such as `1.25`, `1.5`, or `2`. Choose `light` or `dark`. The Android preview uses `home`, `review`, `locked`, `unlock`, `activity`, or `password` as the `screen` extra. Set the `theme` extra to `light` or `dark`. Its optional integer `width` extra limits the layout width in dp.

See [DESIGN.md](DESIGN.md) for the visual system and [asset notices](assets/NOTICES.md) for the official mountain and fonts.

## Wallet directory and wallet management

Use the wallet button to open **Choose wallet**. Each entry shows its name and public receiving address, followed by Lock or Unlock, Copy address, Rename, Backup, and Delete. A tinted row identifies the selected wallet. The copied address is complete. Renaming changes display metadata and leaves the encrypted file and keys intact.

**Settings → Wallet directory → Directory network** selects which network’s folder to view or edit. The app continues to use its active network. To change the active network, use the **Network** section. On desktop, use **Choose folder**. On Android, choose the default internal folder or the Cairn folder on shared storage, or enter an existing local path that Android permits Cairn to read and write. Android's document picker supports encrypted backup import and export. Discovery scans a local filesystem directory.

Put existing encrypted `.wallet` files directly in the directory. The clients refresh the list periodically while open. They ignore malformed files, incompatible networks and symbolic links. If there are multiple copies of the same wallet, the list shows one entry. Keep backups outside the discovery directory. A directory change leaves the old files in place.

Create and restore save a new encrypted file with a generated filename. Restoring an address that is already present reports a duplicate. Backup exports an authenticated encrypted envelope without changing its password. The desktop refuses to overwrite an existing file. Android asks its system picker to create a new document.

The default directory view also checks previously registered paths for valid wallets on the same network identity. Choosing a custom directory switches discovery to that directory alone. Encrypted wallets from the prior chain identities remain readable by their matching release. Older clients may fail to read newer workspace preferences after they have been saved. Use a separate workspace for the candidate when keeping both generations.

**Delete wallet file** requires the selected wallet’s password, including when it is already unlocked. Check the name and full address in the confirmation. Make a valid backup first. Deletion acts on the selected file and leaves other wallets and backups intact. If there are duplicate copies in the discovery directories, move the backup copy out of those directories before deleting. If deletion was interrupted, a hidden `.cairn-delete-…` directory beside the original file can contain its encrypted file. Move it back to its original folder when the original filename is free. On Android, restore from a verified backup if the interrupted file is in private app storage you cannot access.

## Connecting to Testnet

Selecting Testnet opens its own wallet and saved nodes. Desktop users can select the data folder of an existing Testnet node. Start that node if it is stopped, then select **Reconnect** to refresh immediately. Android connects to a Testnet wallet listener by address. For desktop sync, enter a reachable Testnet P2P endpoint in the node's bootstrap peers. Enable **Allow local peers** when using LAN or loopback peers. A running node with zero peers can serve its local chain while awaiting peers.

## Packaging

Build the regular Windows wallet without `visual-fixtures` and build the Windows node with its locked dependencies. Run `assembleLiveDebug testLiveDebugUnitTest lintLiveRelease bundleLiveRelease` in the Android project. Pass the four build outputs to [package-wallet-ui.ps1](../tools/package-wallet-ui.ps1) using its `WindowsWallet`, `WindowsNode`, `AndroidApk`, and `AndroidBundle` parameters. Keep the locked Cargo dependencies available offline and install the pinned Rust toolchain's `rust-docs` component for the bundled licences. The script scans the payload and records SHA-256 checksums. The Android bundle is unsigned, and the debug APK is a device test artifact.
