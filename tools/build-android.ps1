param(
    [string]$Cargo = 'cargo',
    [Parameter(Mandatory)][string]$Ndk,
    [switch]$Offline,
    [switch]$NativeOnly,
    [string]$Destination
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$repo = (Resolve-Path -LiteralPath $root).Path
if (!$Destination) { $Destination = if ($NativeOnly) {'var/android-jni'} else {'dist/Cairn-Android'} }
$ndkRoot = (Resolve-Path -LiteralPath $Ndk).Path
if (!(Select-String -LiteralPath (Join-Path $ndkRoot 'source.properties') -Pattern '^Pkg.Revision = 30\.0\.16248370$')) {
    throw 'Use Android NDK r30, revision 30.0.16248370'
}
if (!$env:JAVA_HOME -or !$env:ANDROID_HOME) { throw 'Set JAVA_HOME and ANDROID_HOME before building' }
$tool = Join-Path $ndkRoot 'toolchains/llvm/prebuilt/windows-x86_64/bin'
$clang = Join-Path $tool 'clang.exe'
$archive = Join-Path $tool 'llvm-ar.exe'
$staging = if ($NativeOnly) {[IO.Path]::GetFullPath($Destination,$repo)} else {Join-Path $repo 'var/android-jni'}
New-Item -ItemType Directory -Force $staging | Out-Null
$previous = $env:CARGO_ENCODED_RUSTFLAGS
$previousLibraries = $env:CAIRN_ANDROID_LIBS
$manifest = Join-Path $repo 'mobile/rust/Cargo.toml'
$metadata = & $Cargo metadata --manifest-path $manifest --locked --offline --no-deps --format-version 1
if ($LASTEXITCODE -ne 0) { throw 'Cannot locate the Android Cargo target directory' }
$buildTarget = ($metadata | ConvertFrom-Json).target_directory
$gradleArguments = @('--no-daemon','--max-workers=2')
$cargoArguments = @('--manifest-path',$manifest,'--locked','--release')
$fetchArguments = @('--manifest-path',$manifest,'--locked','--target','aarch64-linux-android','--target','x86_64-linux-android')
if ($Offline) { $gradleArguments += '--offline'; $cargoArguments += '--offline'; $fetchArguments += '--offline' }
$cargoCache = if ($env:CARGO_HOME) { $env:CARGO_HOME } else {
    Join-Path ([Environment]::GetFolderPath([Environment+SpecialFolder]::UserProfile)) '.cargo'
}
& $Cargo fetch @fetchArguments
if ($LASTEXITCODE -ne 0) { throw 'Locked Android dependency fetch failed' }
$registries = @(Get-ChildItem -LiteralPath (Join-Path $cargoCache 'registry/src') -Directory |
    Select-Object -ExpandProperty FullName)
$pathMappings = ,@($repo,'/cairn')
foreach ($registry in $registries) { $pathMappings += ,@($registry,'/registry') }
try {
    foreach ($spec in @(@('aarch64-linux-android','arm64-v8a'), @('x86_64-linux-android','x86_64'))) {
        $rustTarget = $spec[0]
        $abi = $spec[1]
        $key = $rustTarget.Replace('-','_')
        [Environment]::SetEnvironmentVariable("CC_$key",$clang)
        [Environment]::SetEnvironmentVariable("CFLAGS_$key",("--target=" + $rustTarget + '29'))
        [Environment]::SetEnvironmentVariable("AR_$key",$archive)
        $flags = @('-C',('linker='+$clang),'-C',('link-arg=--target='+$rustTarget+'29'),'-C','link-arg=-Wl,-z,max-page-size=16384')
        foreach ($pair in $pathMappings) {
            foreach ($form in @($pair[0],$pair[0].Replace('\','/')) | Select-Object -Unique) {
                $flags += "--remap-path-prefix=$form=$($pair[1])"
            }
        }
        $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
        try {
            & $Cargo build @cargoArguments --target $rustTarget
            if ($LASTEXITCODE -ne 0) { throw "Rust build failed for $abi" }
        } finally {
            foreach ($variable in @("CC_$key","CFLAGS_$key","AR_$key")) {
                [Environment]::SetEnvironmentVariable($variable,$null)
            }
        }
        $output = Join-Path $staging $abi
        New-Item -ItemType Directory -Force $output | Out-Null
        Copy-Item -LiteralPath (Join-Path $buildTarget "$rustTarget/release/libcairn_mobile.so") -Destination $output
    }
    if ($NativeOnly) { return }
    $env:CAIRN_ANDROID_LIBS = $staging
    Push-Location (Join-Path $repo 'wallet-ui/android')
    try {
        & .\gradlew.bat @gradleArguments testLiveDebugUnitTest testPreviewDebugUnitTest lintLiveRelease assembleLiveDebug bundleLiveRelease
        if ($LASTEXITCODE -ne 0) { throw 'Android validation and packaging failed' }
    } finally { Pop-Location }
    $dest = [IO.Path]::GetFullPath($Destination, $repo)
    if (Test-Path -LiteralPath $dest) { throw 'Move the previous Android candidate before rebuilding' }
    New-Item -ItemType Directory $dest -Force | Out-Null
    $build = Join-Path $repo 'wallet-ui/android/build/outputs'
    $apk = Join-Path $dest 'Cairn-Wallet-rustdev.apk'
    $aab = Join-Path $dest 'Cairn-Wallet-unsigned.aab'
    $apks = @(Get-ChildItem -LiteralPath (Join-Path $build 'apk/live/debug') -Filter '*-live-debug.apk' -File)
    $bundles = @(Get-ChildItem -LiteralPath (Join-Path $build 'bundle/liveRelease') -Filter '*-live-release.aab' -File)
    if ($apks.Count -ne 1 -or $bundles.Count -ne 1) { throw 'Expected one live APK and one live AAB' }
    Copy-Item -LiteralPath $apks[0].FullName -Destination $apk
    Copy-Item -LiteralPath $bundles[0].FullName -Destination $aab
    $androidBin = Join-Path $env:ANDROID_HOME 'build-tools/36.0.0'
    & (Join-Path $androidBin 'zipalign.exe') -c -P 16 4 $apk
    if ($LASTEXITCODE -ne 0) { throw 'APK alignment failed' }
    & (Join-Path $androidBin 'apksigner.bat') verify $apk
    if ($LASTEXITCODE -ne 0) { throw 'APK signature verification failed' }
    @($apk,$aab | ForEach-Object {
        $file = Get-Item -LiteralPath $_
        $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $_).Hash.ToLowerInvariant()
        "$hash  $($file.Name)"
    }) | Set-Content -LiteralPath (Join-Path $dest 'SHA256SUMS') -Encoding utf8NoBOM
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $previous
    $env:CAIRN_ANDROID_LIBS = $previousLibraries
}
