param([string]$Address,[ValidateRange(8,30)][int]$Prefix=24,[switch]$SkipBuild)
$ErrorActionPreference='Stop'
$projectRoot=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$root=Join-Path $env:LOCALAPPDATA 'CairnWallet\LocalSetup\regtest'
$node=Join-Path $projectRoot 'var\runtime\node-v26.13.1-win-x64\node.exe'
if(-not $Address){
    $choices=@(Get-NetIPConfiguration|Where-Object {$_.NetAdapter.Status -eq 'Up' -and $_.IPv4DefaultGateway -and $_.IPv4Address}|Sort-Object InterfaceIndex)
    if($choices.Count -eq 0){throw 'Connect this computer to your local Wi-Fi first'}
    $choice=$choices[0].IPv4Address|Select-Object -First 1
    $Address=$choice.IPAddress
    $Prefix=$choice.PrefixLength
}
Push-Location $projectRoot
try{
    & $node tools/local-setup/wifi.mjs configure $root $Address $Prefix
    if($LASTEXITCODE -ne 0){throw 'Wi-Fi configuration failed; the node was not started'}
    $stateFile=Join-Path $root 'service.json'
    if(Test-Path -LiteralPath $stateFile){
        $state=Get-Content -LiteralPath $stateFile -Raw|ConvertFrom-Json
        if($state.running -and (Get-Process -Id $state.pid -ErrorAction SilentlyContinue)){
            if($state.transportVersion -eq 1){
                $setup=Get-Content -LiteralPath (Join-Path $root 'setup.json') -Raw|ConvertFrom-Json
                & $node src/cli.mjs node status --network regtest --dir $setup.nodeDirectory *> $null
                if($LASTEXITCODE -eq 0){& $node tools/local-setup/control.mjs $root refresh-phone;if($LASTEXITCODE -ne 0){throw 'Gateway refresh failed'}}
            }elseif($state.manageNode -eq $false){
                & $node tools/local-setup/control.mjs $root stop
                if($LASTEXITCODE -ne 0){throw 'The old gateway did not stop gracefully; inspect status before retrying'}
            }else{throw 'The older gateway owns a node. Preserve it and stop it explicitly before upgrading its service'}
        }
    }
    if(-not $SkipBuild){& (Join-Path $PSScriptRoot 'build-local-android.ps1');if(-not $?){throw 'Wi-Fi Android build failed'}}
    Write-Output ('Wi-Fi configured at https://'+$Address+':'+((Get-Content -LiteralPath (Join-Path $root 'setup.json') -Raw|ConvertFrom-Json).httpsPort))
    Write-Output 'Use Allow Wi-Fi.cmd once for the narrow Windows firewall rule. Install the known-signer APK update, then pair over the same Wi-Fi.'
    Write-Output 'The full node was not started. Start it separately when ready, then open Start Wallet.cmd.'
}finally{Pop-Location}
