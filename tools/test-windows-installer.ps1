param(
    [Parameter(Mandatory)][string]$Installer,
    [Parameter(Mandatory)][string]$RunDirectory
)
$ErrorActionPreference = 'Stop'
$setup = (Resolve-Path -LiteralPath $Installer).Path
$root = [IO.Path]::GetFullPath($RunDirectory, (Get-Location).Path)
if (Test-Path -LiteralPath $root) { throw 'Choose a new installer fixture directory' }
New-Item -ItemType Directory $root | Out-Null

function Run-Setup([string]$Executable, [string]$Arguments) {
    $process = Start-Process -FilePath $Executable -ArgumentList $Arguments -WindowStyle Hidden -Wait -PassThru
    $process.ExitCode
}
function Expect-Executables([string]$Path,[string[]]$Expected) {
    $actual = @(Get-ChildItem -LiteralPath $Path -File -Filter '*.exe' |
        Where-Object Name -ne 'Uninstall.exe' | Select-Object -ExpandProperty Name)
    if (@(Compare-Object ($actual | Sort-Object) ($Expected | Sort-Object)).Count) {
        throw 'Installer selected an unexpected executable set'
    }
}

$wallet = Join-Path $root 'wallet only'
$selected = Join-Path $root 'node and cli'
if ((Run-Setup $setup "/S /NOINTEGRATION /COMPONENTS=1 /D=$wallet") -ne 0) { throw 'Wallet-only setup failed' }
Expect-Executables $wallet @('cairn-wallet-desktop.exe')
if ((Run-Setup $setup "/S /NOINTEGRATION /COMPONENTS=10 /D=$selected") -ne 0) { throw 'Node and CLI setup failed' }
Expect-Executables $selected @('cairn-node-desktop.exe','cairn.exe','cairn-node.exe','cairn-wallet.exe','cairn-miner.exe')
$before = (Get-FileHash -LiteralPath (Join-Path $wallet 'cairn-wallet-desktop.exe')).Hash
Set-Content -LiteralPath (Join-Path $wallet 'unrelated.txt') -Value 'Keep this file.'
if ((Run-Setup $setup "/S /NOINTEGRATION /D=$wallet") -ne 0) { throw 'Wallet repair failed' }
Expect-Executables $wallet @('cairn-wallet-desktop.exe')
if ((Get-FileHash -LiteralPath (Join-Path $wallet 'cairn-wallet-desktop.exe')).Hash -ne $before) {
    throw 'Repair installed a different executable'
}
$locked = [IO.File]::Open((Join-Path $wallet 'cairn-wallet-desktop.exe'), 'Open', 'Read', 'Read')
try {
    if ((Run-Setup $setup "/S /NOINTEGRATION /COMPONENTS=4 /D=$wallet") -eq 0) { throw 'Setup replaced a locked component' }
    Expect-Executables $wallet @('cairn-wallet-desktop.exe')
    if ((Get-FileHash -LiteralPath (Join-Path $wallet 'cairn-wallet-desktop.exe')).Hash -ne $before) {
        throw 'Failed upgrade changed the installed executable'
    }
} finally { $locked.Dispose() }

# Model process interruption after moving originals into the recovery journal.
$rollback = New-Item -ItemType Directory -Path (Join-Path $wallet '.cairn-setup-rollback')
$owned = 'cairn-wallet-desktop.exe','LICENSE','README.md','SHA256SUMS','Uninstall.exe','Cairn.setup.ini','Cairn.build'
$utf8 = [Text.UTF8Encoding]::new($false)
[IO.File]::WriteAllText((Join-Path $rollback.FullName 'pending'), ($owned -join "`n"), $utf8)
foreach ($name in 'cairn-wallet-desktop.exe','SHA256SUMS','Cairn.build') {
    Move-Item -LiteralPath (Join-Path $wallet $name) -Destination $rollback.FullName
}
Set-Content -LiteralPath (Join-Path $wallet 'cairn-node-desktop.exe') -Value 'Interrupted replacement'
if ((Run-Setup $setup "/S /NOINTEGRATION /D=$wallet") -ne 0) { throw 'Retry after interrupted update failed' }
Expect-Executables $wallet @('cairn-wallet-desktop.exe')
if (Test-Path -LiteralPath $rollback.FullName) { throw 'Setup did not finish recovering its installation journal' }
$metadata = Join-Path $wallet 'Cairn.setup.ini'
$savedMetadata = [IO.File]::ReadAllBytes($metadata)
try {
    $future = (Get-Content -LiteralPath $metadata -Raw) -replace '(?m)^Version=.*', 'Version=999.0.0'
    [IO.File]::WriteAllText($metadata, $future, $utf8)
    if ((Run-Setup $setup "/S /NOINTEGRATION /COMPONENTS=4 /D=$wallet") -eq 0) { throw 'Setup accepted a downgrade' }
    Expect-Executables $wallet @('cairn-wallet-desktop.exe')
} finally {
    [IO.File]::WriteAllBytes($metadata, $savedMetadata)
}
if ((Run-Setup $setup "/S /NOINTEGRATION /COMPONENTS=4 /D=$wallet") -ne 0) { throw 'In-place component change failed' }
Expect-Executables $wallet @('cairn-miner-desktop.exe')
$other = New-Item -ItemType Directory -Path (Join-Path $root 'unrelated')
$sentinel = Join-Path $other.FullName 'cairn.exe'
Set-Content -LiteralPath $sentinel -Value 'Not owned by Cairn Setup'
if ((Run-Setup $setup "/S /NOINTEGRATION /D=$($other.FullName)") -eq 0) { throw 'Setup accepted an unrelated folder' }
if ((Get-Content -LiteralPath $sentinel -Raw).Trim() -cne 'Not owned by Cairn Setup') { throw 'Setup wrote to an unrelated folder' }
if ((Run-Setup $setup "/S /NOINTEGRATION /COMPONENTS=0 /D=$(Join-Path $root 'invalid')") -eq 0) {
    throw 'Setup accepted an empty component selection'
}
if ((Run-Setup (Join-Path $wallet 'Uninstall.exe') '/S') -ne 0) { throw 'Uninstall after upgrade failed' }
if ((Get-Content -LiteralPath (Join-Path $wallet 'unrelated.txt') -Raw).Trim() -cne 'Keep this file.' -or
    (Test-Path -LiteralPath (Join-Path $wallet 'cairn-miner-desktop.exe'))) {
    throw 'Uninstall did not preserve an unrelated file or left a selected program behind'
}
Expect-Executables $selected @('cairn-node-desktop.exe','cairn.exe','cairn-node.exe','cairn-wallet.exe','cairn-miner.exe')
'Passed selective installation, same-version repair, in-place component changes, locked-file refusal, interrupted-update recovery, downgrade refusal, unrelated-folder protection, and scoped uninstall.'
