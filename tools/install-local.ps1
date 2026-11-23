param(
    [Parameter(Mandatory)][string]$Desktop,
    [ValidatePattern('^[A-Za-z0-9][A-Za-z0-9._-]*$')][string]$FolderName = 'cairn'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$releaseInfo = Get-Content -LiteralPath (Join-Path $root 'wallet-release.json') -Raw | ConvertFrom-Json
& (Join-Path $PSScriptRoot 'check-wallet-release.ps1') -LegacyOnly | Out-Null
$desktopPath = (Resolve-Path -LiteralPath $Desktop).Path
$destination = Join-Path $desktopPath $FolderName
if (Test-Path -LiteralPath $destination) { throw 'The candidate destination already exists' }

$source = @(
    'src','tests','examples','tools','branding','.github','desktop/src','desktop/assets','desktop/Cargo.toml','desktop/Cargo.lock',
    'Cargo.toml','Cargo.lock','rust-toolchain.toml','wallet-release.json','.gitignore','.gitattributes','LICENSE','mobile/README.md',
    'mobile/rust/Cargo.toml','mobile/rust/Cargo.lock','mobile/rust/src','mobile/ios',
    'mobile/android/build.gradle','mobile/android/gradle.properties','mobile/android/settings.gradle',
    'mobile/android/gradlew','mobile/android/gradlew.bat','mobile/android/gradle',
    'mobile/android/app/build.gradle','mobile/android/app/src'
)
$source += @(Get-ChildItem -LiteralPath $root -File -Filter '*.md' | Select-Object -ExpandProperty Name)
$files = [ordered]@{}
function Add-File([IO.FileInfo]$File, [string]$Expected = '') {
    if ($File.Attributes -band [IO.FileAttributes]::ReparsePoint -or
        $File.Extension -match '^\.(js|cjs|mjs|ts|tsx|jsx|wallet|redb|sqlite|key|pem|token|p12|keystore)$') {
        throw 'An unexpected source or local credentials file would be copied'
    }
    $name = [IO.Path]::GetRelativePath($root,$File.FullName)
    if ($name.StartsWith('..') -or [IO.Path]::IsPathRooted($name)) { throw 'Invalid candidate file path' }
    $hash = (Get-FileHash -LiteralPath $File.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($Expected -and $Expected -cne $hash) { throw "Artifact checksum mismatch for $name" }
    $files[$name] = $hash
}

foreach ($relative in $source) {
    $item = Get-Item -LiteralPath (Join-Path $root $relative)
    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw 'Unexpected source link' }
    $children = if ($item.PSIsContainer) { Get-ChildItem -LiteralPath $item.FullName -Recurse -File -Force } else { @($item) }
    foreach ($file in $children) { Add-File $file }
}
$sourceCount = $files.Count
$publicEvidence = @(
    'm26-fuzz.json','m26-profile-migration.json','m26-desktop-process.json','m26-android-device.json',
    'm26-ios-source.json','m26-benchmark.json','m26-android-maven.json','m26-legacy-compatibility.json',
    'm26-demo.json','m26-reproducibility.json','m26-core-package.json','m26-desktop-package.json',
    'm26-android-artifacts.json','m26-core-dependencies.json','m26-desktop-dependencies.json',
    'm26-mobile-rust-dependencies.json','m26-format.log','m26-android-reproducibility.json',
    'm26-android-runtime-licences.json','m27-linux-archive-check.json','m27-linux-dependencies.json',
    'm27-linux-package.json','m27-linux-runtime.json','m27-linux-unprivileged.json',
    'm28-release-desktop-process.json','m28-desktop-package.json','m28-ui-visual-check.json',
    'm29-desktop-dependencies.json','m29-desktop-process.json','m29-desktop-package.json',
    'm29-picker-visual-check.json','m30-desktop-process.json','m30-desktop-package.json',
    'm31-desktop-process.json','m31-desktop-package.json','m33-desktop-process.json',
    'm33-desktop-package.json','m34-desktop-process.json','m34-desktop-package.json',
    'm35-windows-reproducibility.json','m35-windows-package.json','m35-linux-package.json',
    'm35-linux-runtime.json','m35-linux-full-runtime.json','m35-final-desktop-process.json','m35-desktop-package.json',
    'm35-android-artifacts.json','m35-networks.json','m35-demo.json','m35-core-dependencies.json',
    'm35-packaged-networks.json','m35-packaged-demo.json','m35-network-measure.json','m35-clean-build.json',
    'm35-desktop-dependencies.json','m35-mobile-dependencies.json','m35-linux-dependencies.json',
    'm35-android-maven.json','m35-wallet-measure.json','m35-core-measure.json',
    'm35-ios-static.json','m35-fuzz.json','m35-fuzz-stateful.json','m35-disk-full.json',
    'm35-github-jobs.json','m35-github-qualify.json','m35-android-device.json',
    'm36-android-artifacts.json','m36-android-upgrade.json','m36-android-fonts.json',
    'm37-desktop-process.json','m37-desktop-package.json',
    'm38-android-artifacts.json','m38-android-upgrade.json','m38-android-rust-dependencies.json',
    'm38-android-install.json','m39-android-artifacts.json','m39-android-install.json','m39-android-device.json',
    'm39-core-dependencies.json','m39-linux-dependencies.json','m39-desktop-dependencies.json',
    'm39-desktop-linux-dependencies.json','m39-desktop-macos-dependencies.json','m39-android-rust-dependencies.json',
    'm39-ios-rust-dependencies.json','m39-android-maven.json','m39-network-boundaries.json','m39-network-load.json',
    'm39-peer-churn.json','m39-fuzz.json','m39-core-measure.json','m39-wallet-measure.json',
    'm39-packaged-system.json','m39-windows-reproducibility.json','m39-desktop-process.json',
    'm39-desktop-package.json','m39-linux-package.json','m39-linux-runtime.json','m39-ios-source.json',
    'm39-gpu.json','m39-source-privacy.json','m39-ios-reproducibility.json','m39-android-reproducibility.json',
    'm39-script-syntax.json','m39-ci-apps.json','m39-ci-device-kit.json','m39-results.log',
    'wallet-android-artifacts.json','wallet-037-ios-source.json','wallet-037-device.json',
    'wallet-038-ios-source.json','wallet-038-android-artifacts.json','wallet-038-desktop-process.json','wallet-038-device.json',
    'wallet-038-brand-reproduction.json','wallet-038-android-jvm.json','wallet-038-android-install.json',
    'wallet-038-phone-layout.json','wallet-038-core-summary.json','wallet-038-desktop-layout.json','wallet-038-ci-macos.json',
    'wallet-039-ios-source.json','wallet-039-android-artifacts.json','wallet-039-android-install.json',
    'wallet-039-desktop-process.json','wallet-039-desktop-layout.json','wallet-039-device.json','wallet-039-phone-layout.json',
    'wallet-039-ios-repeat.json','wallet-039-logo-alignment.json','wallet-039-android-jvm.json'
)
$walletEvidence = "wallet-$($releaseInfo.version.Replace('.',''))"
$publicEvidence += @(
    "$walletEvidence-android-artifacts.json", "$walletEvidence-android-install.json",
    "$walletEvidence-android-jvm.json", "$walletEvidence-device.json", "$walletEvidence-phone-layout.json",
    "$walletEvidence-ios-source.json", "$walletEvidence-ios-repeat.json", "$walletEvidence-desktop-process.json",
    "$walletEvidence-desktop-layout.json", "$walletEvidence-desktop-package.json"
)
foreach ($name in ($publicEvidence | Select-Object -Unique)) {
    $path = Join-Path $root "evidence/$name"
    if (Test-Path -LiteralPath $path -PathType Leaf) { Add-File (Get-Item -LiteralPath $path) }
}
$releases = @()
$androidRelease = "Cairn-Android-$($releaseInfo.version)"
foreach ($release in @('cairn-windows-x64-m39',$releaseInfo.desktop,$androidRelease)) {
    $folder = Join-Path $root "dist/$release"
    $sums = Join-Path $folder 'SHA256SUMS'
    if (!(Test-Path -LiteralPath $sums -PathType Leaf)) { throw "Release package missing: $release" }
    if ($release -ceq $androidRelease) {
        $androidGate = Get-Content -LiteralPath (Join-Path $root "evidence/wallet-$($releaseInfo.version.Replace('.',''))-android-artifacts.json") -Raw | ConvertFrom-Json
        if (!$androidGate.apkSignature -or !$androidGate.alignment16K -or !$androidGate.bundletoolValidated) {
            throw 'Android artifact validation is required'
        }
        foreach ($artifact in @('Cairn-Wallet-rustdev.apk','Cairn-Wallet-unsigned.aab')) {
            $proof = @($androidGate.artifacts | Where-Object artifact -CEQ $artifact)
            $hash = (Get-FileHash -LiteralPath (Join-Path $folder $artifact) -Algorithm SHA256).Hash.ToLowerInvariant()
            if ($proof.Count -ne 1 -or $proof[0].sha256 -cne $hash) { throw 'Android artifact differs from the verified build' }
        }
    }
    $lines = @(Get-Content -LiteralPath $sums)
    if (!$lines.Count) { throw "Empty checksums for $release" }
    foreach ($line in $lines) {
        if ($line -cnotmatch '^([0-9a-f]{64})  ([A-Za-z0-9_+./-]+)$') { throw 'Malformed checksum line' }
        $path = [IO.Path]::GetFullPath((Join-Path $folder $Matches[2]))
        if (!$path.StartsWith($folder + [IO.Path]::DirectorySeparatorChar,[StringComparison]::OrdinalIgnoreCase)) {
            throw 'Artifact path outside release directory'
        }
        Add-File (Get-Item -LiteralPath $path) $Matches[1]
    }
    Add-File (Get-Item -LiteralPath $sums)
    $releases += $release
}
foreach ($archiveName in @("Cairn-iOS-$($releaseInfo.version)-source.zip",'cairn-linux-x64-m39.tar.gz')) {
    $archive = Join-Path $root "dist/$archiveName"
    if (!(Test-Path -LiteralPath "$archive.sha256" -PathType Leaf)) { throw "Release archive missing: $archiveName" }
    $digest = (Get-Content -LiteralPath "$archive.sha256" -Raw).Trim().Split(' ')[0]
    if ($digest -cnotmatch '^[0-9a-f]{64}$') { throw 'Malformed archive checksum' }
    Add-File (Get-Item -LiteralPath $archive) $digest
    Add-File (Get-Item -LiteralPath "$archive.sha256")
    $releases += $archiveName
}
$staging = Join-Path $desktopPath ('.' + $FolderName + '-staging-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $staging | Out-Null
foreach ($name in $files.Keys) {
    $from = Join-Path $root $name
    $to = Join-Path $staging $name
    New-Item -ItemType Directory -Path (Split-Path -Parent $to) -Force | Out-Null
    Copy-Item -LiteralPath $from -Destination $to
    if ((Get-FileHash -LiteralPath $to -Algorithm SHA256).Hash.ToLowerInvariant() -cne $files[$name]) {
        throw 'Copied file checksum differs from the staged file'
    }
}
$exports = 0
$logNames = @('m26-core-tests.log','m26-desktop-tests.log','m26-mobile-bridge-tests.log',
              'm26-clippy.log','m26-android-abi-build.log','m28-release-tests.log',
              'm28-release-build.log','m28-release-clippy.log','m29-desktop-tests.log',
              'm29-desktop-build.log','m29-desktop-clippy.log','m30-final-desktop-tests.log',
              'm30-desktop-build.log','m30-desktop-clippy.log','m31-desktop-tests.log',
              'm31-desktop-build.log','m31-desktop-clippy.log','m33-final-desktop-tests.log',
              'm33-desktop-build.log','m33-desktop-clippy.log','m34-desktop-tests.log',
              'm34-desktop-build.log','m34-desktop-clippy.log','m35-core-tests.log',
              'm35-desktop-tests.log','m35-mobile-tests.log','m35-android-build.log',
              'm35-core-clippy.log','m35-desktop-clippy.log','m35-mobile-clippy.log',
              'm35-final-desktop-build.log','m35-packaged-system.log','m35-linux-full-tests.log','m36-android-result.log','m38-result.log',
              'm37-desktop-result.log')
foreach ($log in $logNames) {
    $inputLog = Join-Path $root "evidence/$log"
    if (!(Test-Path -LiteralPath $inputLog -PathType Leaf)) { continue }
    $summary = @(Get-Content -LiteralPath $inputLog | Where-Object {
        $_ -match '^(running \d+ tests?$|test [A-Za-z0-9_]+ \.{3} ok$|test result: |\s*Finished .* profile|BUILD SUCCESSFUL|\d+ actionable tasks|> Task :app:(testDebugUnitTest|lintRelease|bundleRelease|assembleDebugAndroidTest)(\s|$))'
    })
    $targetLog = Join-Path $staging "evidence/$log"
    New-Item -ItemType Directory -Path (Split-Path -Parent $targetLog) -Force | Out-Null
    @('Validation result excerpt', '') + $summary | Set-Content -LiteralPath $targetLog -Encoding utf8
    $exports += 1
}
$resolvedStaging = Get-Item -LiteralPath $staging
if ($resolvedStaging.FullName -cne $staging -or $resolvedStaging.Attributes -band [IO.FileAttributes]::ReparsePoint -or
    [IO.Path]::GetDirectoryName($destination) -cne $desktopPath -or (Test-Path -LiteralPath $destination)) {
    throw 'Candidate export paths changed during verification'
}
[IO.Directory]::Move($staging,$destination)
[ordered]@{project=$destination;sourceFilesVerified=$sourceCount;copiedFilesVerified=$files.Count;
    validationLogExcerpts=$exports;releases=$releases} |
    ConvertTo-Json -Depth 4
