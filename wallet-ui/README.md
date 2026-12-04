# Cairn wallet clients

The desktop app is in `desktop/` and the Android app is in `android/`. The iOS client is in `clients/ios/`. All use the same wallet and node implementation. See [build instructions](../BUILD.md) and the [connection specification](../CONNECTION.md).

Start desktop with `cairn-wallet-desktop`. For a disposable Windows session use `cairn-wallet-desktop.exe --data-dir scratch --network regtest`. The wallet can create a local node or connect to a wallet endpoint after the node operator authorizes the connecting wallet identity.

Choose a wallet to unlock or create one in the active network. Copy its receiving address from Receive. Use encrypted backup and restore for recovery. A backup needs its original password. Keep encrypted wallet files and connection identity files private and outside release archives.

Run `pwsh ./tools/build-android.ps1 -Ndk PATH_TO_NDK` from the repository root. Install the development APK on an authorized test device or sign the release bundle with approved store credentials. Use a new local profile for end-to-end tests.
