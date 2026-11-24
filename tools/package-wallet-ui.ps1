param(
    [Parameter(Mandatory)][string]$WindowsWallet,
    [Parameter(Mandatory)][string]$WindowsNode,
    [Parameter(Mandatory)][string]$AndroidApk,
    [Parameter(Mandatory)][string]$AndroidBundle,
    [Parameter(Mandatory)][string]$Destination,
    [ValidatePattern('^[a-f0-9]{40}$')][string]$SourceRevision,
    [string[]]$Inventories = @(),
    [string[]]$ValidationRecords = @(),
    [string]$Cargo = 'cargo',
    [string]$Rustc = 'rustc'
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$target = [IO.Path]::GetFullPath($Destination, (Get-Location).ProviderPath)
if (Test-Path -LiteralPath $target) { throw 'Choose a new destination for the wallet package' }
$files = @(
    @($WindowsWallet, 'Windows/cairn-wallet-desktop.exe', '.exe'),
    @($WindowsNode, 'Windows/cairn-rust.exe', '.exe'),
    @($AndroidApk, 'Android/CairnNativeWallet-live-debug.apk', '.apk'),
    @($AndroidBundle, 'Android/CairnNativeWallet-live-release-unsigned.aab', '.aab'),
    @((Join-Path $repo 'LICENSE'), 'LICENSE', ''),
    @((Join-Path $repo 'wallet-ui/assets/OFL-Inter.txt'), 'OFL-Inter.txt', '.txt'),
    @((Join-Path $repo 'wallet-ui/assets/LICENSE-Phosphor.txt'), 'LICENSE-Phosphor.txt', '.txt')
)
foreach ($inventory in $Inventories) {
    $files += ,@($inventory, ('Inventory/' + [IO.Path]::GetFileName($inventory)), '.json')
}
foreach ($record in $ValidationRecords) {
    $files += ,@($record, ('Validation/' + [IO.Path]::GetFileName($record)), '.json')
}
$names = [Collections.Generic.HashSet[string]]::new([StringComparer]::OrdinalIgnoreCase)
foreach ($item in $files) {
    if (!(Test-Path -LiteralPath $item[0] -PathType Leaf) -or
        [IO.Path]::GetExtension($item[0]) -ine $item[2] -or !$names.Add($item[1])) {
        throw "Missing, unexpected, or repeated artifact: $($item[1])"
    }
}
$parent = Split-Path -Parent $target
New-Item -ItemType Directory -Path $parent -Force | Out-Null
$stage = Join-Path $parent ('.cairn-delivery-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $stage | Out-Null
foreach ($item in $files) {
    $file = Join-Path $stage $item[1]
    New-Item -ItemType Directory -Path (Split-Path -Parent $file) -Force | Out-Null
    Copy-Item -LiteralPath $item[0] -Destination $file
}
$boundaries = @(
    @('Cargo.toml', 'x86_64-pc-windows-gnu'),
    @('wallet-ui/desktop/Cargo.toml', 'x86_64-pc-windows-gnu'),
    @('mobile/rust/Cargo.toml', 'aarch64-linux-android'),
    @('mobile/rust/Cargo.toml', 'x86_64-linux-android')
)
$crates = foreach ($boundary in $boundaries) {
    $metadata = & $Cargo metadata --locked --offline --format-version 1 `
        --manifest-path (Join-Path $repo $boundary[0]) --filter-platform $boundary[1]
    if ($LASTEXITCODE -ne 0) { throw "Cannot read locked dependencies for $($boundary[0])" }
    ($metadata | ConvertFrom-Json).packages | Where-Object source
}
$notices = Join-Path $stage 'Third-Party'
New-Item -ItemType Directory -Path $notices | Out-Null
foreach ($crate in ($crates | Sort-Object name,version -Unique)) {
    $path = Join-Path $notices ($crate.name + '-' + $crate.version)
    New-Item -ItemType Directory -Path $path | Out-Null
    Get-ChildItem -LiteralPath (Split-Path -Parent $crate.manifest_path) -File |
        Where-Object Name -Match '^(license|licence|copying|notice|unlicense)([._-]|$)' |
        Copy-Item -Destination $path
    @($crate.license, ('https://crates.io/crates/' + $crate.name)) |
        Set-Content -LiteralPath (Join-Path $path 'licence-source.txt') -Encoding utf8NoBOM
}
$sysroot = (& $Rustc --print sysroot | Out-String).Trim()
if ($LASTEXITCODE -ne 0) { throw 'Cannot find Rust toolchain notices' }
$rustDocuments = Join-Path $sysroot 'share/doc/rust'
Copy-Item -LiteralPath (Join-Path $rustDocuments 'licenses'),(Join-Path $rustDocuments 'COPYRIGHT-library.html') `
    -Destination $notices -Recurse
if ($SourceRevision) {
    $SourceRevision | Set-Content -LiteralPath (Join-Path $stage 'SOURCE-REVISION') -Encoding utf8NoBOM
}
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'install-wallet-windows.ps1') -Destination (Join-Path $stage 'Install-Cairn.ps1')
@'
CAIRN Wallet

Windows: run Install-Cairn.ps1 from the extracted package to install for the current user.
For portable use, open Windows/cairn-wallet-desktop.exe. Windows/cairn-rust.exe is the node and wallet CLI.
Android: the debug APK is for testing. Updating an existing installation requires its original signing certificate.
The release AAB needs an authorized Play signing workflow before upload.
Inventory lists the resolved dependencies. Third-Party contains the Rust dependency and toolchain notices.
'@ | Set-Content -LiteralPath (Join-Path $stage 'README.txt') -Encoding utf8NoBOM
& (Join-Path $PSScriptRoot 'privacy.ps1') -Path $stage | Out-Host
$sums = @(Get-ChildItem -LiteralPath $stage -File -Recurse | Sort-Object FullName | ForEach-Object {
    $name = [IO.Path]::GetRelativePath($stage, $_.FullName).Replace('\','/')
    $hash = (Get-FileHash -LiteralPath $_.FullName).Hash.ToLowerInvariant()
    "$hash  $name"
})
[IO.File]::WriteAllText((Join-Path $stage 'SHA256SUMS'), ($sums -join "`n") + "`n")
if ((Split-Path -Parent (Resolve-Path -LiteralPath $stage).Path) -ine (Resolve-Path -LiteralPath $parent).Path) {
    throw 'The package staging directory is outside its destination parent'
}
[IO.Directory]::Move($stage, $target)
[pscustomobject]@{files=$sums.Count;destination=$target;source=$SourceRevision} | ConvertTo-Json -Compress
