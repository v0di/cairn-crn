# Complete release criteria

The release has three distinct gates. Each requires its own evidence.

Windows x64 and Linux x86-64 CLI packages have passed packaged system tests. The Linux results are from an offline Alpine virtual machine. Consult the validation report for results on the current source revision, app builds, physical devices and public operation. [Validation report](VALIDATION_REPORT.md)

## CLI and node

- Build release archives for supported platforms and verify startup from a freshly extracted package. Exercise mining, a signed transfer, both sides of legacy backup compatibility, and chain verification. Check storage-format migration with production-like archival profiles. Linux x86-64 and Windows x64 are the first CLI distribution targets.
- Verify clean shutdown, partial-write and disk-full handling, malformed traffic under load, reconnect after a partition, and prolonged multi-peer operation. Measure sync delay, relay delay, peak memory, disk growth and queue limits under a representative transaction workload.
- Produce checksums, software inventories and licence notices with each archive. Compare two clean builds, record their environments, and verify every archive against the published checksum manifest before promotion.

## Desktop and mobile wallets

Ship wallet changes as a coordinated desktop, Android and iOS release. Record the release and build in `wallet-release.json`, match the Android and iOS metadata and run `tools/check-wallet-release.ps1`. The hosted `wallet-release` job requires successful desktop, Android and iOS checks. The local export requires the desktop package, verified Android APK and AAB, and checksummed iOS source archive. Record device runs and store signing separately.

- Run the Windows, Linux and macOS GUI on target systems. Exercise restore, node selection, local mining and sending through the installed application. Verify sizing, dark mode, keyboard interaction and value hiding.
- On Android, install the native build on an authorized device and run the instrumented wallet test. Scan a real desktop QR, pair over Wi-Fi, restore an encrypted backup, and track a confirmed transfer and a reorganisation.
- On macOS with Xcode, build iOS for the simulator and a device. Run the same restore, QR, signing and history flows. Build the signed Android and iOS packages using the owner’s release identities after device checks pass.
- Reassess the Android build dependency findings before signing. Verify package upgrade behavior with the previous installed app. Confirm the restored address, balance and history before retiring the legacy client and profile.

## Public operation

- Run a public Testnet rehearsal with independently operated nodes, archival sources, mining and reachable bootstrap hosts. Verify syncing, peer discovery after bootstrap loss, monitoring, and recovery across multiple internet connections.
- Record the production builds, release signers, source revision, supported platforms, known limitations and incident contacts. Validate that release packages have no local addresses, test wallets, keys or operator credentials.
- Publish or enable public Mainnet services only after the release and operating gates pass and the owner authorizes the launch. See [Security](SECURITY.md) and [Validation](VALIDATION_REPORT.md).
