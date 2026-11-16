$ErrorActionPreference='Stop'
$projectRoot=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$node=Join-Path $projectRoot 'var\runtime\node-v26.13.1-win-x64\node.exe'
$dataDirectory=Join-Path $env:LOCALAPPDATA 'CairnWallet\LocalSetup\regtest'
Push-Location $projectRoot
try{
    & $node tools/local-setup/control.mjs $dataDirectory refresh-phone
    if($LASTEXITCODE -ne 0){throw 'Pairing refresh failed; inspect gateway status before retrying'}
    Write-Output 'Fresh code ready in desktop Settings / Set up phone. Node and existing sessions preserved.'
}finally{Pop-Location}
