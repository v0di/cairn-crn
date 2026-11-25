# Build and release

The core requires Rust 1.100.0, Cargo, and the platform's standard linker. The desktop wallet manifest is `wallet-ui/desktop/Cargo.toml`. The wallet uses native OpenGL and platform accessibility. The standard Linux build needs Wayland, X11, XKB and OpenGL development packages as documented by the CI job.

The Windows and macOS desktop pickers use the operating system dialogs. On Linux, the desktop app uses the XDG Desktop Portal with the downstream picker fallback documented by its dependency. The CLI can perform backup and restoration on headless systems. [Native picker documentation](https://docs.rs/rfd/latest/rfd/)

## Windows GNU

Install the pinned Windows GNU toolchain and its licence documentation:

```powershell
rustup toolchain install 1.100.0-x86_64-pc-windows-gnu --profile minimal --component rustfmt --component clippy --component rust-docs
$env:RUSTUP_TOOLCHAIN = '1.100.0-x86_64-pc-windows-gnu'
cargo fetch --locked
cargo fetch --locked --manifest-path wallet-ui/desktop/Cargo.toml
```

The tested host needed additional GNU assembler and DLL import-library tools. Install the checksum-verified w64devkit release in a local build-tools directory. The x64 v2.10.0 release used in this candidate had SHA-256 `18d0a4c71a166f8401ab6305781bec5882b40b5e06ba9807c61cb5f3b3c6325e`. Verify against the asset digest before extraction. Use the toolchain's bundled linker and provide a full path to the w64devkit DLL tool. Replace the example path below with your own extracted build-tools path. [w64devkit release](https://github.com/skeeto/w64devkit/releases/tag/v2.10.0)

```powershell
$kitBin = (Resolve-Path 'var/w64devkit/w64devkit/bin').Path
$builtIn = Join-Path (rustc --print sysroot) 'lib/rustlib/x86_64-pc-windows-gnu/bin/self-contained'
$env:Path = $builtIn + ';' + $kitBin + ';' + $env:Path
$env:CC_x86_64_pc_windows_gnu = Join-Path $kitBin 'gcc.exe'
$env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = Join-Path $builtIn 'x86_64-w64-mingw32-gcc.exe'
$env:CARGO_ENCODED_RUSTFLAGS = @('-C','link-self-contained=yes','-C',('dlltool='+(Join-Path $kitBin 'dlltool.exe'))) -join [char]31
cargo test --release --locked --offline
cargo test --release --locked --offline --manifest-path wallet-ui/desktop/Cargo.toml
cargo build --release --locked --offline --manifest-path wallet-ui/desktop/Cargo.toml
```

The initial build hit a missing GNU assembler. Explicitly selecting the verified external DLL tool while keeping the bundled Rust linker resolved this. A separate clean build hit the legacy Windows path length ceiling inside the DLL tool. The packaging script uses short scratch paths.

## Windows wallet release paths

The package privacy check also covers source locations in generated OpenGL bindings. Build the desktop wallet with a known target directory and remap the target directory alongside the source and registry paths. Symbol stripping removes the PE symbol table. Generated source locations also need compiler remapping because the executable can retain them in panic diagnostics.

```powershell
$projectRoot = (Resolve-Path -LiteralPath '.').Path
$env:CARGO_TARGET_DIR = Join-Path $projectRoot 'var/windows-release-target'
$cacheRoot = if ($env:CARGO_HOME) { $env:CARGO_HOME } else {
    Join-Path ([Environment]::GetFolderPath('UserProfile')) '.cargo'
}
$flags = @('-C','link-self-contained=yes','-C',('dlltool='+(Join-Path $kitBin 'dlltool.exe')),
           '-C','strip=symbols','-C','link-arg=-Wl,--no-insert-timestamp')
$mappings = @(
    @{ Path = $projectRoot; Prefix = '/cairn' }
    @{ Path = $env:CARGO_TARGET_DIR; Prefix = '/build' }
)
foreach ($registry in (Get-ChildItem -LiteralPath (Join-Path $cacheRoot 'registry/src') -Directory)) {
    $mappings += @{ Path = $registry.FullName; Prefix = '/registry' }
}
foreach ($item in $mappings) {
    foreach ($path in @($item.Path, $item.Path.Replace('\','/')) | Select-Object -Unique) {
        $flags += "--remap-path-prefix=$path=$($item.Prefix)"
    }
}
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
cargo build --release --locked --offline --manifest-path wallet-ui/desktop/Cargo.toml
```

Use the resulting executable with the wallet package script. That script checks the final package for machine-specific paths and secret-like data before generating checksums.

## Linux CLI

The Linux x86-64 CLI package targets static musl. Building it on Linux requires the pinned Rust toolchain, `musl-gcc`, GNU or LLVM `readelf`, and PowerShell 7.4 or newer to assemble the archive. On Debian or Ubuntu, the native compiler and reader are in the `musl-tools` and `binutils` packages. To build on another host, set the equivalent cross compiler for the bundled ring C code. The script uses Rust's bundled LLD.

```powershell
rustup target add x86_64-unknown-linux-musl
rustup component add rust-docs
cargo fetch --locked --target x86_64-unknown-linux-musl
$env:CC_x86_64_unknown_linux_musl = 'musl-gcc'
./tools/inventory.ps1 -Target x86_64-unknown-linux-musl -Audit -Output evidence/m27-linux-dependencies.json
./tools/package-linux.ps1
```

The packager compares two builds from separate source directories, checks their ELF loader dependencies and scans the staged files for local paths and secret-like data. The archive includes an executable-mode CLI, checksums and third-party notices. Run the tests with `cargo test --release --locked --target x86_64-unknown-linux-musl`. Set `CAIRN_TEST_BIN` to the absolute path of the unpacked executable to run the system suite against the distributed binary.

## Package

With PowerShell 7, the offline core package uses two independent source copies, a timestamp-free PE linker setting, symbol stripping and path remapping. The following records the Rust dependency licences and advisory results, builds twice, compares hashes and scans the packaged files before listing checksums.

```powershell
./tools/inventory.ps1 -Audit -Output evidence/m26-core-dependencies.json
./tools/package.ps1 -Inventory evidence/m26-core-dependencies.json -Destination dist/cairn-windows-x64 -Reproducibility evidence/core-reproducibility.json
```

Run `./tools/privacy.ps1 -Path dist/cairn-windows-x64` after assembling the package. Keep private profiles, build caches and raw evidence outside any distributed artifact. The two clean builds are a same-host check. Cross-platform jobs and different-build-host reproducibility are separate. The [mobile build guide](mobile/README.md) covers the Android APK and bundle and the iOS build.
