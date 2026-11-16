param([switch]$ResolveDependencies)
$ErrorActionPreference='Stop'
$projectDirectory=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$dataDirectory=Join-Path $env:LOCALAPPDATA 'CairnWallet\LocalSetup\regtest'
$publicCa=Join-Path $dataDirectory 'tls\cairn-local-ca.crt'
if(-not (Test-Path -LiteralPath $publicCa)){throw 'Start the local setup before building its app-only trust profile'}
$toolEnvironment=Get-Content -LiteralPath (Join-Path $projectDirectory 'var\mobile-toolchain\environment.json') -Raw|ConvertFrom-Json
$env:JAVA_HOME=$toolEnvironment.javaHome
$env:ANDROID_HOME=$toolEnvironment.sdkRoot
$env:ANDROID_SDK_ROOT=$toolEnvironment.sdkRoot
$env:GRADLE_USER_HOME=$toolEnvironment.gradleUserHome
$env:ANDROID_USER_HOME=Join-Path $projectDirectory 'var\mobile-toolchain\android-user'
$env:Path=(Join-Path $env:JAVA_HOME 'bin')+';'+$env:Path
foreach($name in @('CAIRN_UPLOAD_KEYSTORE','CAIRN_UPLOAD_STORE_PASSWORD','CAIRN_UPLOAD_KEY_ALIAS','CAIRN_UPLOAD_KEY_PASSWORD')){if([Environment]::GetEnvironmentVariable($name)){throw 'Clear production signing variables before the local debug build'}}
$destination=Join-Path $dataDirectory 'android'
New-Item -ItemType Directory -Path $destination -Force|Out-Null
$node=Join-Path $projectDirectory 'var\runtime\node-v26.13.1-win-x64\node.exe'
Push-Location $projectDirectory
try{
    & $node apps/tools/build.mjs --mobile *> (Join-Path $destination 'assets.log')
    if($LASTEXITCODE -ne 0){throw 'Local mobile UI build failed; inspect android/assets.log'}
    Push-Location apps
    try{& $node node_modules/@capacitor/cli/bin/capacitor sync android *> (Join-Path $destination 'sync.log');if($LASTEXITCODE -ne 0){throw 'Local Android plugin sync failed'}}finally{Pop-Location}
}finally{Pop-Location}
$transportJson=& $node (Join-Path $PSScriptRoot 'wifi.mjs') show $dataDirectory
if($LASTEXITCODE -ne 0){throw 'Local transport configuration failed; no APK was built'}
$transport=$transportJson|ConvertFrom-Json
$localHosts=($transport.trustHosts -join ',')
Push-Location (Join-Path $projectDirectory 'apps\mobile\android')
try{
    $gradleArguments=@('--no-daemon','--max-workers=2',('-PcairnLocalCa='+$publicCa),('-PcairnLocalHosts='+$localHosts),':app:assembleDebug',':app:assembleDebugAndroidTest',':app:testDebugUnitTest',':app:lintDebug')
    if(-not $ResolveDependencies){$gradleArguments=@('--offline')+$gradleArguments}
    & .\gradlew.bat @gradleArguments *> (Join-Path $destination 'build.log')
    if($LASTEXITCODE -ne 0){throw ('Local Android build failed; inspect '+(Join-Path $destination 'build.log'))}
}finally{Pop-Location}
$apk=Join-Path $destination 'Cairn-Wallet-local.apk'
$previousHash=$null
$acceptedPrevious=@()
$previousRecord=Join-Path $destination 'build.json'
if(Test-Path -LiteralPath $previousRecord){
    if((Get-Item -LiteralPath $previousRecord).Length -gt 8192){throw 'Previous local build record is oversized'}
    $prior=Get-Content -LiteralPath $previousRecord -Raw|ConvertFrom-Json
    if($prior.format -eq 1 -and $prior.network -eq 'regtest' -and $prior.apkSha256 -match '^[0-9a-f]{64}$'){
        $previousHash=$prior.apkSha256
        $acceptedPrevious=@(@($prior.acceptedPreviousApkSha256)+@($prior.apkSha256)|Where-Object {$_ -match '^[0-9a-f]{64}$'}|Select-Object -Unique|Select-Object -Last 8)
    }
}
Copy-Item -LiteralPath (Join-Path $projectDirectory 'apps\mobile\android\app\build\outputs\apk\debug\app-debug.apk') -Destination $apk -Force
$record=[pscustomobject]@{acceptedPreviousApkSha256=$acceptedPrevious;previousApkSha256=$previousHash;format=1;network='regtest';debugOnly=$true;trustScope=('Cairn app / exact hosts: '+$localHosts);trustHosts=@($transport.trustHosts);phoneEndpoint=$transport.endpoint;apk=$apk;apkSha256=(Get-FileHash -LiteralPath $apk -Algorithm SHA256).Hash.ToLower();caSha256=(Get-FileHash -LiteralPath $publicCa -Algorithm SHA256).Hash.ToLower()}
$temporary=Join-Path $destination ('build.'+[Guid]::NewGuid().ToString('N')+'.tmp')
[IO.File]::WriteAllText($temporary,($record|ConvertTo-Json),[Text.UTF8Encoding]::new($false))
Move-Item -LiteralPath $temporary -Destination $previousRecord -Force
$record|ConvertTo-Json
