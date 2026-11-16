$ErrorActionPreference='Stop'
$project=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$node=Join-Path $project 'var\runtime\node-v26.13.1-win-x64\node.exe'
$root=Join-Path $env:LOCALAPPDATA 'CairnWallet\LocalSetup\regtest'
& $node (Join-Path $PSScriptRoot 'wifi.mjs') disable $root
if($LASTEXITCODE -ne 0){throw 'Wi-Fi configuration could not be disabled'}
$stateFile=Join-Path $root 'service.json'
if(Test-Path -LiteralPath $stateFile){
    $state=Get-Content -LiteralPath $stateFile -Raw|ConvertFrom-Json
    if($state.running -and (Get-Process -Id $state.pid -ErrorAction SilentlyContinue)){
        if($state.manageNode -eq $false){& $node (Join-Path $PSScriptRoot 'control.mjs') $root stop;if($LASTEXITCODE -ne 0){throw 'Gateway stop failed'}}
        elseif($state.transportVersion -eq 1){& $node (Join-Path $PSScriptRoot 'control.mjs') $root refresh-phone;if($LASTEXITCODE -ne 0){throw 'Gateway refresh failed'}}
        else{throw 'Stop the older node-owning gateway explicitly before applying USB mode'}
    }
}
Write-Output 'Wi-Fi disabled. Start Wallet restores USB access when your node is running. Remove the Cairn rule with allow-wifi-firewall.ps1 -Remove as administrator.'
