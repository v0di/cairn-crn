# Build Cairn

## Current verification entry points

Use the commands in this guide with the current `cairn` and standalone Node, Wallet, and Miner binaries. Older records still refer to pre-cutover profile and gateway commands. `test-37m-reset.ps1`, `test-address-listener.ps1`, `test-peer-churn.ps1`, `test-profile-migration.ps1`, and `measure-sync.ps1` describe earlier binaries. For the current protocol, use the chain, network and transport test targets, `verify-networks.ps1`, and `repeat-network.ps1`.

### Peer stability and storage faults

Run the bounded authenticated workload from the current source:

```sh
cargo test --release --locked --test clients sustained_authenticated_sync_and_reconnect -- --exact --ignored --nocapture
```

The workload samples two nodes throughout three periods of synchronization, checks the wallet against independently calculated rewards, restarts a follower on its saved profile, and replays both archives. It defaults to 90 seconds of observation and accepts `CAIRN_ENDURANCE_SECONDS` from 30 through 300. On Windows, use `tools/repeat-network.ps1 -Scenario Endurance -NetworkTest CLIENT_TEST_EXECUTABLE -Repeats 1 -Evidence NEW_EVIDENCE_FILE` to collect process resource peaks and the fixture's relay, wallet scan, restart and storage readings. This workload replaces the peer-stability script for retired gateway commands. Its original script and results remain available in Git history.

GitHub Actions runs a 45-second workload on Linux for ordinary changes and a 120-second workload on scheduled or manual runs. The Linux job also runs the read-only, truncated data, link and disk-exhaustion checks in disposable storage. The Windows job exercises the release privacy fixtures.

Install Rust with rustup. The repository pins Rust 1.100.0. Cargo uses the committed lockfiles.

Use `RUST_TEST_THREADS=1` for the core suite so separate tests do not compete for the process-wide key derivation budget. Set it with `$env:RUST_TEST_THREADS = '1'` in PowerShell.

```sh
cargo build --locked --release
cargo build --locked --release --manifest-path wallet-ui/desktop/Cargo.toml
cargo test --locked --release --all-features --all-targets
cargo test --locked --release --manifest-path mobile/rust/Cargo.toml
```

The node and CLI are in `target/release/cairn` and the desktop wallet is in `wallet-ui/desktop/target/release/cairn-wallet-desktop`. Both executables have an `.exe` extension on Windows. The first desktop start accepts `--data-dir` for a disposable directory and `--network regtest` for local evaluation. Direct Cargo builds use your host toolchain. Windows requires working native Rust link tools and a desktop resource compiler. Linux desktop requires the OpenGL and window system dependencies listed in CI.

The root build also produces `cairn-node`, `cairn-wallet` and `cairn-miner`. The desktop package builds `cairn-node-desktop` and `cairn-miner-desktop` alongside the existing wallet. Build a single command with `cargo build --locked --release --bin cairn-node`, or a single graphical tool with `cargo build --locked --release --manifest-path wallet-ui/desktop/Cargo.toml --bin cairn-node-desktop`. See the [independent services guide](docs/INDEPENDENT_SERVICES.md) for the corresponding commands and service requirements.

## Verify network profiles

Build the release CLI and the network integration test from the same source.
Set `$NetworkTestExecutable` to the full path printed by Cargo for `tests/network.rs`.
Use a new run directory for the disposable archives and network log.

```powershell
cargo build --locked --release --bin cairn
cargo test --locked --release --test network --no-run
pwsh ./tools/verify-networks.ps1 -Exe ./target/release/cairn.exe -NetworkTest $NetworkTestExecutable
```

The check verifies all three genesis archives and their expected work, rejects foreign networks without changing the archive, then exercises real loopback node processes through the integration suite.

## Windows installer

Build the seven Windows x64 executables from one source revision. Place the
core CLI commands and three desktop programs in one verified binary directory.
Use the NSIS 3.13 command-line compiler and the Windows .NET Framework compiler.
Desktop builds use the Windows SDK resource compiler on MSVC (set `RC` to
override its location) or GNU windres. Check each app's version in Settings
or in Windows Properties under Details.
The builder tests the update helper, verifies executable architecture, scans the
payload for private data and machine paths, and records both payload and installer
checksums. [NSIS MakeNSIS documentation](https://nsis.sourceforge.io/Docs/Chapter3.html)

```powershell
$Revision = git rev-parse HEAD
pwsh ./tools/package-windows-installer.ps1 -MakeNsis $MakeNsis -BinDirectory $WindowsBinaries -SourceRevision $Revision -Destination ./dist/windows-setup
```

Download `Cairn-Windows-Setup.exe` from the latest stable release. The filename
stays the same across releases. Setup shows its version and, for an installed
copy, the existing version and directory. If you use Setup from 0.10.0 or
earlier, download the new installer once to switch to the new filename.

Setup offers separate Wallet, Node, Miner, and command-line tool choices. Start menu
and desktop shortcuts are independent options for the chosen desktop apps. Fresh
installations default to the current user's `Programs\Cairn\Current` folder under
`%LOCALAPPDATA%`. Setup looks for an existing registered Cairn installation and
updates it in its original folder, with its existing component and shortcut
choices selected. Close running Cairn apps before updating. Reopening the same
Setup supports repairing that version or changing its installed components.

If older Setup runs left several registered copies, Setup selects the newest
verified installation. If versions match, it selects the first path in
case-insensitive alphabetical order. Use `/D=` to target a different registered
copy explicitly. Setup refuses downgrades and occupied folders it cannot identify.
An older portable or unregistered copy has no version registration for a safe
upgrade. Install it to a new folder or use Windows Setup for future updates.

An update keeps the Windows registration and refreshes the selected shortcuts
with the new version, for example `Cairn Wallet 0.10.1`. Installed program
filenames stay stable. To remove a recognized installation, choose **Uninstall
Cairn** on the first page and confirm the version and directory. Setup removes
its programs and shortcuts. Wallets, node databases, settings and
unrelated files are outside the replacement set. If an upgrade is interrupted,
rerun Setup for that installation to recover the file transaction.

Interactive Setup checks the latest stable GitHub release by default. If a newer
version has the expected Windows attachment, Setup checks its size and GitHub’s
SHA-256 digest over HTTPS before launching it with the selected components and
shortcuts. Clear the update choice for offline setup. If GitHub cannot be reached
or the repository needs sign-in, Setup reports that it could not check and
continues with its included version. A detected update that fails verification or
installation stops with an error. Automatic delivery trusts GitHub’s account,
HTTPS certificate validation and release asset digest. The installer is unsigned.
[GitHub release metadata](https://docs.github.com/en/rest/releases/releases#get-the-latest-release)

Silent setup skips the network check. For controlled tests, use `/NOINTEGRATION`
to skip shortcuts and Windows registration. `/COMPONENTS=` takes a mask with
Wallet 1, Node 2, Miner 4 and CLI 8. Run `tools/test-windows-installer.ps1` with
the exact installer and a disposable directory to verify installation, repair,
locked-file refusal, interrupted-update recovery and removal. For registered
upgrade checks, build with `-InstallerFixture` and use
`tools/test-windows-installer-legacy.ps1` with an older released installer and its
`installer.json`. The fixture build uses separate registration and shortcuts
and is for tests only. [NSIS command-line options](https://nsis.sourceforge.io/Which_command_line_parameters_can_be_used_to_configure_installers)

New desktop Node setups enable authenticated peers, public wallet synchronization,
and public mining. The default listener is loopback, so remote devices require
an operator-selected listen address and a reachable network route. Starting
a saved profile from its card restores that profile's service choices.

To regenerate the platform icons from the Cairn mountain and bundled Phosphor
Fill font, run `powershell.exe -File tools/build-app-icons.ps1 -Windres <path-to-windres>`
on Windows. The app badges are Wallet, Network and CPU.

## Android

On Windows, install JDK 21, Android SDK platform 37, build-tools 36.0.0 and NDK 30.0.16248370. Install the two Rust Android targets. Set `JAVA_HOME` and `ANDROID_HOME`.

```powershell
rustup target add aarch64-linux-android x86_64-linux-android
pwsh ./tools/build-android.ps1 -Ndk (Join-Path $env:ANDROID_HOME 'ndk/30.0.16248370')
```

The APK is a development installation and has a distinct application ID. The AAB requires approved Android signing for distribution. Keep signing material outside the repository.

Run `pwsh ./tools/check-wallet-release.ps1` to check core and client version alignment. Use `tools/verify-android.ps1` to check the APK signature, package metadata and native library contents.

## iOS

On macOS, install Xcode, the simulator SDK and the Rust targets.

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios
cargo fetch --locked --manifest-path mobile/rust/Cargo.toml
xcodebuild -project clients/ios/CairnWorkspace.xcodeproj -scheme Cairn -configuration Debug -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' CODE_SIGNING_ALLOWED=NO build
```

Distribution signing and simulator verification are separate. See the [validation report](VALIDATION_REPORT.md) for actually executed checks.
