param([Parameter(Mandatory=$true)][string]$Address,[ValidateRange(1,100)][int]$Count=12)
$ErrorActionPreference='Stop'
$projectRoot=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$node=Join-Path $projectRoot 'var\runtime\node-v26.13.1-win-x64\node.exe'
$dataDirectory=Join-Path $env:LOCALAPPDATA 'CairnWallet\LocalSetup\regtest'
$config=Get-Content -LiteralPath (Join-Path $dataDirectory 'setup.json') -Raw|ConvertFrom-Json
if($config.network -ne 'regtest'){throw 'Test mining is restricted to explicit regtest setup'}
$nodeDirectory=$config.nodeDirectory
if(-not $nodeDirectory){$nodeDirectory=Join-Path $dataDirectory 'node'}
Push-Location $projectRoot
try{
    & $node src/cli.mjs address validate --network regtest --address $Address
    if($LASTEXITCODE -ne 0){throw 'Use the exact public regtest receiving address from your wallet'}
    & $node src/cli.mjs mine local --network regtest --dir $nodeDirectory --address $Address --count $Count
    if($LASTEXITCODE -ne 0){throw 'Regtest mining did not complete; inspect the node status'}
}finally{Pop-Location}