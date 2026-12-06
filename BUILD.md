# Build Cairn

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
