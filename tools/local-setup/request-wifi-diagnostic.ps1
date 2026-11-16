param([string]$DataDirectory)
$ErrorActionPreference='Stop'
$project=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$node=Join-Path $project 'var\runtime\node-v26.13.1-win-x64\node.exe'
if(-not $DataDirectory){
    if(-not $env:LOCALAPPDATA){throw 'Windows local application-data directory is unavailable'}
    $DataDirectory=Join-Path $env:LOCALAPPDATA 'CairnWallet\LocalSetup\regtest'
}
if(-not (Test-Path -LiteralPath $node)){throw 'Pinned Node runtime is missing; follow BUILD.md'}
Write-Output 'Read-only node/gateway/TLS checks. No administrator prompt, packet capture or firewall changes.'
& $node (Join-Path $PSScriptRoot 'check.mjs') $DataDirectory
if($LASTEXITCODE -ne 0){throw 'Local checks failed. Check that your selected node and gateway are running. No settings were changed.'}
Write-Output 'Local checks passed. Phone access also requires the same trusted Wi-Fi and a valid app pairing.'
