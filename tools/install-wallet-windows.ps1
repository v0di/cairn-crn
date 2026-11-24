[CmdletBinding()]
param([string]$InstallRoot = (Join-Path $env:LOCALAPPDATA 'Programs\Cairn'), [switch]$NoShortcut)
$ErrorActionPreference = 'Stop'

if (![Environment]::Is64BitOperatingSystem) {
    throw 'This Cairn package requires 64-bit Windows.'
}
$verified = @{}
foreach ($entry in Get-Content -LiteralPath (Join-Path $PSScriptRoot 'SHA256SUMS')) {
    if ($entry -cnotmatch '^([0-9a-f]{64})  ([A-Za-z0-9._/+ -]+)$') {
        throw 'Invalid checksum entry.'
    }
    $sha, $relative = $Matches[1], $Matches[2]
    if ($relative.StartsWith('/') -or $relative -match '(^|/)\.\.?(/|$)' -or $verified.ContainsKey($relative)) {
        throw 'Invalid package path or duplicate entry.'
    }
    $payload = Get-Item -LiteralPath (Join-Path $PSScriptRoot $relative)
    if ($payload.PSIsContainer -or $payload.Attributes -band [IO.FileAttributes]::ReparsePoint -or
        (Get-FileHash -LiteralPath $payload.FullName).Hash -ine $sha) {
        throw "Package checksum mismatch for $relative."
    }
    $verified[$relative] = $sha
}
$wallet = 'Windows/cairn-wallet-desktop.exe'
$node = 'Windows/cairn-rust.exe'
if (!$verified.ContainsKey($wallet) -or !$verified.ContainsKey($node)) { throw 'Incomplete Windows package.' }

$root = (New-Item -ItemType Directory -Path $InstallRoot -Force).FullName
$version = $verified[$wallet].Substring(0,16)
$destination = Join-Path $root $version
if (!(Test-Path -LiteralPath $destination)) {
    $stage = (New-Item -ItemType Directory -Path (Join-Path $root ('.stage-'+[Guid]::NewGuid().ToString('N')))).FullName
    foreach ($file in @($wallet,$node)) {
        Copy-Item -LiteralPath (Join-Path $PSScriptRoot $file) -Destination $stage
    }
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'LICENSE') -Destination $stage
    [IO.Directory]::Move($stage,$destination)
}
foreach ($file in @($wallet,$node)) {
    $name = Split-Path -Leaf $file
    if ((Get-FileHash -LiteralPath (Join-Path $destination $name)).Hash -ine $verified[$file]) {
        throw "Installed file checksum mismatch for $name."
    }
}
if (!$NoShortcut) {
    $programs = [Environment]::GetFolderPath('Programs')
$shell = New-Object -ComObject WScript.Shell
$shortcut = $shell.CreateShortcut((Join-Path $programs 'Cairn Wallet.lnk'))
$shortcut.TargetPath = Join-Path $destination (Split-Path -Leaf $wallet)
$shortcut.WorkingDirectory = $destination
$shortcut.Description = 'Open Cairn Wallet'
    $shortcut.Save()
}
Write-Output "Installed Cairn Wallet to $destination. Open it from the Start menu."
