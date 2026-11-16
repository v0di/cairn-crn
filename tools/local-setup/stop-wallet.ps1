param([string]$DataDirectory=(Join-Path $env:LOCALAPPDATA 'CairnWallet\LocalSetup\regtest'))
$ErrorActionPreference='Stop'
$projectRoot=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$node=Join-Path $projectRoot 'var\runtime\node-v26.13.1-win-x64\node.exe'
$dataDirectory=[IO.Path]::GetFullPath($DataDirectory)
$stateFile=Join-Path $dataDirectory 'service.json'
if(-not (Test-Path -LiteralPath $stateFile)){Write-Output 'No local setup service has been started.';exit 0}
$state=Get-Content -LiteralPath $stateFile -Raw|ConvertFrom-Json
$service=Get-Process -Id $state.pid -ErrorAction SilentlyContinue
if(-not $state.running -or -not $service){Write-Output 'Local setup service is already stopped.';exit 0}
$expectedExecutable=if($state.executable){$state.executable}else{$node}
if($service.Path -ne $expectedExecutable){throw 'Recorded process identity differs; no process was stopped'}
Push-Location $projectRoot
try{
    if($state.control -eq 1){
        & $node tools/local-setup/control.mjs $dataDirectory stop
    }else{
        if($state.nodeDirectory -ne (Join-Path $dataDirectory 'node')){throw 'Legacy service does not own the selected node; no shutdown was attempted'}
        & $node src/cli.mjs node shutdown --network regtest --dir $state.nodeDirectory
    }
    if($LASTEXITCODE -ne 0){throw 'Graceful shutdown failed; no process was force-terminated'}
    $deadline=[DateTime]::UtcNow.AddSeconds(20)
    while((Get-Process -Id $state.pid -ErrorAction SilentlyContinue) -and [DateTime]::UtcNow -lt $deadline){Start-Sleep -Milliseconds 300}
    if(Get-Process -Id $state.pid -ErrorAction SilentlyContinue){throw 'Service has not exited yet; preserve data and inspect its log'}
    if($state.manageNode -eq $false){Write-Output 'Wallet gateways stopped. The existing desktop node is still running.'}else{Write-Output 'Setup-owned node and wallet gateways stopped.'}
}finally{Pop-Location}
