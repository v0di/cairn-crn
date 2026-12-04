$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$release = Get-Content -LiteralPath (Join-Path $root 'wallet-release.json') -Raw | ConvertFrom-Json
if ($release.version -cnotmatch '^\d+\.\d+\.\d+$' -or
    ($release.build -isnot [int] -and $release.build -isnot [long]) -or
    $release.build -lt 1 -or $release.build -gt [int]::MaxValue) {
    throw 'Invalid Cairn release metadata'
}
$version = [regex]::Escape($release.version)
foreach ($path in @('Cargo.toml','mobile/rust/Cargo.toml','wallet-ui/desktop/Cargo.toml')) {
    $manifest = Get-Content -LiteralPath (Join-Path $root $path) -Raw
    if ($manifest -cnotmatch ('(?m)^version = "' + $version + '"\s*$')) {
        throw "Package version mismatch in $path"
    }
}
$xcode = Get-Content -LiteralPath (Join-Path $root 'clients/ios/CairnWorkspace.xcodeproj/project.pbxproj') -Raw
if ([regex]::Matches($xcode, "(?m)^\s*MARKETING_VERSION\s*=\s*$version;\s*$").Count -ne 2 -or
    [regex]::Matches($xcode, "(?m)^\s*CURRENT_PROJECT_VERSION\s*=\s*$($release.build);\s*$").Count -ne 2) {
    throw 'The iOS project does not match the release metadata'
}
[ordered]@{version=$release.version;build=$release.build} | ConvertTo-Json -Compress
