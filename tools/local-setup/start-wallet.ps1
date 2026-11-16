param([switch]$NoApp)
$ErrorActionPreference='Stop'
$projectRoot=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$node=Join-Path $projectRoot 'var\runtime\node-v26.13.1-win-x64\node.exe'
$runtimeInfo=& $node (Join-Path $projectRoot 'apps\tools\electron-runtime.mjs')
if($LASTEXITCODE -ne 0){throw 'Pinned desktop runtime is missing or corrupt; follow apps/README.md'}
$electron=($runtimeInfo|ConvertFrom-Json).executable
if(-not (Test-Path -LiteralPath $node) -or -not (Test-Path -LiteralPath $electron)){throw 'Pinned Node/Electron is missing; follow apps/README.md installation first'}
if(-not $env:LOCALAPPDATA){throw 'Windows local application-data directory is unavailable'}
$dataDirectory=Join-Path $env:LOCALAPPDATA 'CairnWallet\LocalSetup\regtest'
New-Item -ItemType Directory -Path $dataDirectory -Force|Out-Null
$configFile=Join-Path $dataDirectory 'setup.json'
$encoding=[Text.UTF8Encoding]::new($false)
if(Test-Path -LiteralPath $configFile){
    $config=Get-Content -LiteralPath $configFile -Raw|ConvertFrom-Json
    if($config.format -ne 1 -or $config.network -ne 'regtest' -or $config.projectDirectory -ne $projectRoot){throw 'Existing setup configuration differs; it has not been overwritten'}
}else{
    $chosen=$null
    foreach($candidate in @(39490,39590,39690)){
        $listeners=@()
        try{
            foreach($port in @($candidate,($candidate+1))){$listener=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,$port);$listeners+=,$listener;$listener.Start()}
            $chosen=$candidate
        }catch{}finally{foreach($listener in $listeners){$listener.Stop()}}
        if($chosen){break}
    }
    if(-not $chosen){throw 'Local setup ports are busy; existing processes were left running'}
    $config=[pscustomobject]@{format=1;network='regtest';projectDirectory=$projectRoot;httpPort=$chosen;httpsPort=($chosen+1)}
}
$ownedNode=Join-Path $dataDirectory 'node'
$profile=Join-Path $dataDirectory 'desktop-profile'
$nodeDirectory=$ownedNode
if($config.nodeDirectory){$nodeDirectory=[IO.Path]::GetFullPath($config.nodeDirectory)}
$connectionFile=Join-Path $profile 'connection.json'
if(Test-Path -LiteralPath $connectionFile){
    $connection=Get-Content -LiteralPath $connectionFile -Raw|ConvertFrom-Json
    if(-not $connection.nodeDir){throw 'Desktop connection configuration is invalid; it was preserved'}
    $nodeDirectory=[IO.Path]::GetFullPath($connection.nodeDir)
}
$manageNode=$nodeDirectory -eq $ownedNode
$walletAlreadyRunning=$false
$desktopRecord=Join-Path $dataDirectory 'desktop-process.json'
if(Test-Path -LiteralPath $desktopRecord){
    $lastDesktop=Get-Content -LiteralPath $desktopRecord -Raw|ConvertFrom-Json
    $runningDesktop=Get-Process -Id $lastDesktop.pid -ErrorAction SilentlyContinue
    if($runningDesktop -and $runningDesktop.Path -eq $electron -and [Math]::Abs(($runningDesktop.StartTime.ToUniversalTime()-([DateTimeOffset]$lastDesktop.started).UtcDateTime).TotalSeconds) -lt 5){$walletAlreadyRunning=$true}
}
Push-Location $projectRoot
try{
    if(-not $manageNode){
        $health=& $node src/cli.mjs node status --network regtest --dir $nodeDirectory
        if($LASTEXITCODE -ne 0 -or ($health|ConvertFrom-Json).network -ne 'regtest'){throw 'The desktop-selected existing regtest node must be running; no existing node was started or stopped'}
    }
    $stateFile=Join-Path $dataDirectory 'service.json'
    $ready=$false
    if(Test-Path -LiteralPath $stateFile){
        $previous=Get-Content -LiteralPath $stateFile -Raw|ConvertFrom-Json
        if($previous.running -and (Get-Process -Id $previous.pid -ErrorAction SilentlyContinue)){
            if($previous.nodeDirectory -ne $nodeDirectory -or $previous.control -ne 1){throw 'A gateway uses the previous connection. Stop it with stop-wallet.ps1 first; node data and wallet remain preserved'}
            $health=& $node src/cli.mjs node status --network regtest --dir $nodeDirectory 2>$null
            if($LASTEXITCODE -eq 0){$ready=$true}
        }
    }
    $config|Add-Member -NotePropertyName nodeDirectory -NotePropertyValue $nodeDirectory -Force
    $config|Add-Member -NotePropertyName manageNode -NotePropertyValue $manageNode -Force
    $temporary=$configFile+'.'+[Guid]::NewGuid().ToString('N')+'.tmp'
    [IO.File]::WriteAllText($temporary,($config|ConvertTo-Json),$encoding)
    Move-Item -LiteralPath $temporary -Destination $configFile -Force
    if(-not $walletAlreadyRunning -or -not (Test-Path -LiteralPath (Join-Path $projectRoot 'apps\dist\build.json'))){
        & $node apps/tools/build.mjs *> (Join-Path $dataDirectory 'app-build.log')
        if($LASTEXITCODE -ne 0){throw 'Wallet UI build failed; inspect app-build.log in the local setup data folder'}
    }
    $tls=Join-Path $dataDirectory 'tls'
    if(-not (Test-Path -LiteralPath (Join-Path $tls 'wallet.crt'))){
        & $node apps/tools/dev-cert.mjs $tls *> (Join-Path $dataDirectory 'certificate-setup.log')
        if($LASTEXITCODE -ne 0){throw 'Development certificate setup failed; existing certificates were not replaced'}
    }
    if(-not $ready){
        $service=Join-Path $PSScriptRoot 'service.mjs'
        $backend=Start-Process -FilePath $node -ArgumentList @(('"'+$service+'"'),('"'+$dataDirectory+'"')) -WorkingDirectory $projectRoot -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $dataDirectory 'service.stdout.log') -RedirectStandardError (Join-Path $dataDirectory 'service.stderr.log')
        $deadline=[DateTime]::UtcNow.AddSeconds(45)
        while([DateTime]::UtcNow -lt $deadline){
            if($backend.HasExited){throw 'Wallet gateway could not start; inspect service.stderr.log in the setup data folder'}
            if(Test-Path -LiteralPath $stateFile){$state=Get-Content -LiteralPath $stateFile -Raw|ConvertFrom-Json;if($state.running -and $state.pid -eq $backend.Id){$ready=$true;break}}
            Start-Sleep -Milliseconds 300
        }
        if(-not $ready){throw 'Wallet gateway did not become ready within45 seconds'}
    }
    $state=Get-Content -LiteralPath $stateFile -Raw|ConvertFrom-Json
    if(-not $NoApp -and -not $walletAlreadyRunning){
        $env:ELECTRON_RUN_AS_NODE=$null
        $entry=Join-Path $projectRoot 'apps\desktop\main.mjs'
        $window=Start-Process -FilePath $electron -ArgumentList @(('"'+$entry+'"'),'--node-dir',('"'+$nodeDirectory+'"'),'--profile',('"'+$profile+'"')) -WorkingDirectory $projectRoot -WindowStyle Normal -PassThru -RedirectStandardOutput (Join-Path $dataDirectory 'desktop.stdout.log') -RedirectStandardError (Join-Path $dataDirectory 'desktop.stderr.log')
        [IO.File]::WriteAllText($desktopRecord,([pscustomobject]@{pid=$window.Id;started=[DateTime]::UtcNow.ToString('o');profileDirectory=$profile}|ConvertTo-Json),$encoding)
    }
    [pscustomobject]@{network='regtest';nodeRunning=$true;nodeDirectory=$nodeDirectory;manageNode=$manageNode;walletLaunchRequested=(-not $NoApp -and -not $walletAlreadyRunning);walletAlreadyRunning=$walletAlreadyRunning;dataDirectory=$dataDirectory;profileDirectory=$profile;browserUrl=$state.browserUrl;phoneUrl=$state.phoneUrls[0];createdWalletDuringSetup=$false}|ConvertTo-Json
}finally{Pop-Location}
