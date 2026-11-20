param(
    [string]$Cargo = 'cargo',
    [string]$Core = 'dist/Cairn-Rust-windows-x64',
    [Parameter(Mandatory)][string]$DesktopBinary,
    [string]$Destination = 'dist/Cairn-Wallet-Rust-windows-x64',
    [string]$Inventory = 'evidence/desktop-windows-dependencies.json',
    [string]$RuntimeEvidence = 'evidence/desktop-process.json'
)
$ErrorActionPreference = 'Stop'
$corePath = (Resolve-Path -LiteralPath $Core).Path
$desktop = Get-Item -LiteralPath $DesktopBinary
if ($desktop.Name -cne 'cairn-wallet.exe') { throw 'Expected Windows desktop executable' }
$output = [IO.Path]::GetFullPath($Destination,(Get-Location).Path)
if (Test-Path -LiteralPath $output) { throw 'Choose a new desktop artifact directory' }
$inventoryData = Get-Content -LiteralPath $Inventory -Raw | ConvertFrom-Json
$lockHash = (Get-FileHash 'desktop/Cargo.lock' -Algorithm SHA256).Hash.ToLowerInvariant()
if ($inventoryData.target -cne 'x86_64-pc-windows-gnu' -or $inventoryData.lockSha256 -cne $lockHash -or
    !$inventoryData.auditedAt -or $inventoryData.advisories.Count) { throw 'Windows desktop dependency proof is required' }
$gate = Get-Content -LiteralPath $RuntimeEvidence -Raw | ConvertFrom-Json
$desktopHash = (Get-FileHash -LiteralPath $desktop.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
if (!$gate.runningAfterStartup -or $gate.sha256 -cne $desktopHash) { throw 'Desktop startup evidence is required' }
$manifest = Get-Content -LiteralPath (Join-Path $corePath 'SHA256SUMS')
foreach ($entry in $manifest) {
    $match = [regex]::Match($entry,'^([0-9a-f]{64})  ([A-Za-z0-9_+./-]+)$')
    if (!$match.Success) { throw 'Malformed core checksum' }
    $file = [IO.Path]::GetFullPath((Join-Path $corePath $match.Groups[2].Value))
    if (!$file.StartsWith($corePath + [IO.Path]::DirectorySeparatorChar,[StringComparison]::OrdinalIgnoreCase) -or
        (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant() -cne $match.Groups[1].Value) {
        throw 'Core payload does not match verified checksums'
    }
}
Copy-Item -LiteralPath $corePath -Destination $output -Recurse
Copy-Item -LiteralPath $desktop.FullName -Destination $output
Copy-Item -LiteralPath $Inventory -Destination (Join-Path $output 'DESKTOP-SBOM.json')
$fontNotices = Join-Path $output 'third-party/source-sans-3'
New-Item -ItemType Directory -Path $fontNotices | Out-Null
Copy-Item -LiteralPath 'desktop/assets/OFL-SourceSans3.txt' -Destination $fontNotices
$metadata = (& $Cargo metadata --manifest-path desktop/Cargo.toml --filter-platform x86_64-pc-windows-gnu --locked --offline --format-version 1 | Out-String) | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw 'Desktop lock metadata unavailable' }
foreach ($crate in @($metadata.packages | Where-Object { $_.source })) {
    $folder = Join-Path $output ('third-party/' + $crate.name + '-' + $crate.version)
    if (Test-Path -LiteralPath $folder) { continue }
    New-Item -ItemType Directory $folder | Out-Null
    Get-ChildItem -LiteralPath (Split-Path -Parent $crate.manifest_path) -File |
        Where-Object { $_.Name -match '^(license|copying|notice|unlicense)([._-]|$)' } |
        Copy-Item -Destination $folder
    @($crate.license, ("https://crates.io/crates/" + $crate.name)) |
        Set-Content -Encoding utf8 (Join-Path $folder 'licence-source.txt')
}
& "$PSScriptRoot/privacy.ps1" -Path $output | Out-Host
$files = @(Get-ChildItem -LiteralPath $output -File -Recurse | Where-Object { $_.Name -cne 'SHA256SUMS' } | Sort-Object FullName)
@($files | ForEach-Object {
    $relative = [IO.Path]::GetRelativePath($output,$_.FullName).Replace('\','/')
    $hash = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $relative"
}) | Set-Content -Encoding utf8NoBOM (Join-Path $output 'SHA256SUMS')
[ordered]@{directory=$Destination;payloadFiles=$files.Count;desktopSha256=$desktopHash} | ConvertTo-Json
