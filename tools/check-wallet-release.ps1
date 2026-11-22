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
    [regex]::Matches($android, "(?m)^\s*versionCode\s+$build\s*$").Count -ne 1 -or
    [regex]::Matches($ios, "(?m)^\s*MARKETING_VERSION\s*=\s*$version;\s*$").Count -ne 2 -or
    [regex]::Matches($ios, "(?m)^\s*CURRENT_PROJECT_VERSION\s*=\s*$build;\s*$").Count -ne 2) {
    throw 'Android and iOS versions must match wallet-release.json'
}
[ordered]@{version=$release.version;build=$build;desktop=$release.desktop} | ConvertTo-Json
