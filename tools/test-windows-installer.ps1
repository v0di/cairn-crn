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
if ((Run-Setup $setup "/S /NOINTEGRATION /COMPONENTS=4 /D=$wallet") -eq 0) { throw 'Setup allowed an existing installation to be replaced' }
if ((Get-FileHash -LiteralPath (Join-Path $wallet 'cairn-wallet-desktop.exe')).Hash -ne $before) {
    throw 'Setup changed the existing installation'
}
if ((Run-Setup $setup "/S /NOINTEGRATION /COMPONENTS=0 /D=$(Join-Path $root 'invalid')") -eq 0) {
    throw 'Setup accepted an empty component selection'
}
Set-Content -LiteralPath (Join-Path $wallet 'unrelated.txt') -Value 'This file must survive uninstall.'
if ((Run-Setup (Join-Path $wallet 'Uninstall.exe') '/S') -ne 0) { throw 'Wallet uninstall failed' }
if (!(Test-Path -LiteralPath (Join-Path $wallet 'unrelated.txt')) -or
    (Test-Path -LiteralPath (Join-Path $wallet 'cairn-wallet-desktop.exe'))) {
    throw 'Uninstall did not preserve an unrelated file or left a selected program behind'
}
Expect-Executables $selected @('cairn-node-desktop.exe','cairn.exe','cairn-node.exe','cairn-wallet.exe','cairn-miner.exe')
'Passed selective installation, coexistence, conflict protection, and scoped uninstall.'
