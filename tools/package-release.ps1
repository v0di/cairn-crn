param(
    [Parameter(Mandatory)][string]$Destination,
    [Parameter(Mandatory)][ValidatePattern('^[a-f0-9]{40}$')][string]$SourceRevision,
    [string]$WindowsCli,
    [string]$LinuxCli,
    [string]$Desktop,
    [string]$AndroidApk,
    [string]$AndroidBundle,
    [string]$IosSource,
    [string]$SourceArchive,
    [string]$Notices,
    [string[]]$Inventories = @()
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$entries = [ordered]@{}
if ($WindowsCli) { $entries['Windows/cairn.exe'] = $WindowsCli }
if ($LinuxCli) { $entries['Linux/cairn'] = $LinuxCli }
if ($Desktop) { $entries['Windows/cairn-wallet-desktop.exe'] = $Desktop }
if ($AndroidApk) { $entries['Android/Cairn-Wallet-dev.apk'] = $AndroidApk }
if ($AndroidBundle) { $entries['Android/Cairn-Wallet-unsigned.aab'] = $AndroidBundle }
if ($IosSource) { $entries['iOS/Cairn-Wallet-source.zip'] = $IosSource }
if ($SourceArchive) { $entries['Source/Cairn-source.zip'] = $SourceArchive }
if ($Notices) { $entries['licenses/THIRD_PARTY_NOTICES.txt'] = $Notices }
if (!$entries.Count) { throw 'Provide a validated Cairn executable or mobile package' }
if ($WindowsCli -and $Desktop) { $entries['install-windows.ps1'] = Join-Path $PSScriptRoot 'install-wallet-windows.ps1' }
if ($LinuxCli) { $entries['install-linux.sh'] = Join-Path $PSScriptRoot 'install-linux.sh' }
foreach ($name in 'LICENSE','README.md','BUILD.md','VALIDATION_REPORT.md') {
    $entries[$name] = Join-Path $repo $name
}
$entries['docs/ORIGINAL_CLIENT_RESTORATION.md'] = Join-Path $repo 'docs/ORIGINAL_CLIENT_RESTORATION.md'
foreach ($name in 'OFL-Inter.txt','LICENSE-Phosphor.txt') {
    $entries["licenses/$name"] = Join-Path $repo "wallet-ui/assets/$name"
}
foreach ($inventory in $Inventories) {
    $leaf = [IO.Path]::GetFileName($inventory)
    if ($leaf -cnotmatch '^[a-z0-9][a-z0-9-]{0,56}\.json$') { throw 'Invalid inventory filename' }
    $name = "inventory/$leaf"
    if ($entries.Contains($name)) { throw "Duplicate inventory $leaf" }
    $entries[$name] = $inventory
}

$sources = [ordered]@{}
foreach ($name in $entries.Keys) {
    $source = Get-Item -LiteralPath $entries[$name]
    if ($source.PSIsContainer -or $source.Length -eq 0 -or ($source.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Expected a nonempty regular file for $name"
    }
    $sources[$name] = $source.FullName
}
$target = [IO.Path]::GetFullPath($Destination, (Get-Location).ProviderPath)
if (Test-Path -LiteralPath $target) { throw 'Use a new release directory' }
$parent = Split-Path -Parent $target
$stage = Join-Path $parent ('.cairn-release-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $stage -Force | Out-Null
foreach ($name in $sources.Keys) {
    $out = Join-Path $stage $name
    New-Item -ItemType Directory -Path (Split-Path -Parent $out) -Force | Out-Null
    Copy-Item -LiteralPath $sources[$name] -Destination $out
}
Set-Content -LiteralPath (Join-Path $stage 'SOURCE_REVISION') -Value $SourceRevision -Encoding ascii
& (Join-Path $PSScriptRoot 'privacy.ps1') -Path $stage
$hashes = Get-ChildItem -LiteralPath $stage -File -Recurse | Sort-Object FullName | ForEach-Object {
    $name = [IO.Path]::GetRelativePath($stage, $_.FullName).Replace('\','/')
    $hash = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $name"
}
Set-Content -LiteralPath (Join-Path $stage 'SHA256SUMS') -Value $hashes -Encoding ascii
# Publishing a directory rename on the same volume keeps incomplete packages out of the destination.
if (Test-Path -LiteralPath $target) { throw 'Release destination appeared during assembly' }
[IO.Directory]::Move($stage, $target)
