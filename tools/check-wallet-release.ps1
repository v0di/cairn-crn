param([switch]$LegacyOnly)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$release = Get-Content -LiteralPath (Join-Path $root 'wallet-release.json') -Raw | ConvertFrom-Json
if ($release.version -cnotmatch '^\d+\.\d+\.\d+$' -or
    ($release.build -isnot [long] -and $release.build -isnot [int]) -or $release.build -lt 1 -or
    $release.desktop -cnotmatch '^cairn-wallet-windows-x64[-a-z0-9]*$') {
    throw 'Invalid wallet release metadata'
}
$android = Get-Content -LiteralPath (Join-Path $root 'mobile/android/app/build.gradle') -Raw
$ios = Get-Content -LiteralPath (Join-Path $root 'mobile/ios/Cairn.xcodeproj/project.pbxproj') -Raw
$version = [regex]::Escape($release.version)
$build = $release.build
if ([regex]::Matches($android, "(?m)^\s*versionName\s+'$version'\s*$").Count -ne 1 -or
    [regex]::Matches($android, "(?m)^\s*versionCode\s+$build\s*$").Count -ne 1) {
    throw 'Legacy Android must match wallet-release.json'
}
if ($LegacyOnly) {
    [ordered]@{version=$release.version;build=$build;desktop=$release.desktop} | ConvertTo-Json
    return
}
$ui = $release.walletUi
if ($ui.desktopVersion -cnotmatch '^\d+\.\d+\.\d+$' -or
    $ui.androidVersion -cnotmatch '^\d+\.\d+\.\d+$' -or
    ($ui.androidBuild -isnot [long] -and $ui.androidBuild -isnot [int]) -or $ui.androidBuild -lt 1) {
    throw 'Invalid primary desktop or Android wallet metadata'
}
if ($ui.iosVersion -cnotmatch '^\d+\.\d+\.\d+$' -or
    ($ui.iosBuild -isnot [long] -and $ui.iosBuild -isnot [int]) -or $ui.iosBuild -lt 1) {
    throw 'Invalid iOS release metadata'
}
$iosVersion = [regex]::Escape($ui.iosVersion)
$iosBuild = $ui.iosBuild
if ([regex]::Matches($ios, "(?m)^\s*MARKETING_VERSION\s*=\s*$iosVersion;\s*$").Count -ne 2 -or
    [regex]::Matches($ios, "(?m)^\s*CURRENT_PROJECT_VERSION\s*=\s*$iosBuild;\s*$").Count -ne 2) {
    throw 'The iOS project must match the primary iOS release metadata'
}
$desktopManifest = Get-Content -LiteralPath (Join-Path $root 'wallet-ui/desktop/Cargo.toml') -Raw
$uiGradle = Get-Content -LiteralPath (Join-Path $root 'wallet-ui/android/build.gradle') -Raw
$desktopVersion = [regex]::Escape($ui.desktopVersion)
$androidVersion = [regex]::Escape($ui.androidVersion)
$androidBuild = $ui.androidBuild
if ([regex]::Matches($desktopManifest, "(?m)^version = `"$desktopVersion`"\s*$").Count -ne 1 -or
    [regex]::Matches($uiGradle, "(?m)^\s*versionName\s+'$androidVersion'\s*$").Count -ne 1 -or
    [regex]::Matches($uiGradle, "(?m)^\s*versionCode\s+$androidBuild\s*$").Count -ne 1) {
    throw 'The primary desktop and Android sources must match wallet-release.json'
}
[ordered]@{version=$release.version;build=$build;desktop=$release.desktop;walletUi=$ui} | ConvertTo-Json
