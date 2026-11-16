param([string]$Serial)
$ErrorActionPreference='Stop'
$projectRoot=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..')).Path
$dataDirectory=Join-Path $env:LOCALAPPDATA 'CairnWallet\LocalSetup\regtest'
$adb=Join-Path $projectRoot 'var\mobile-toolchain\android-sdk\platform-tools\adb.exe'
$devices=@(& $adb devices|Select-Object -Skip 1|Where-Object {$_ -match '^\S+\s+device\s*$'}|ForEach-Object {($_ -split '\s+')[0]}|Where-Object {$_ -notlike 'emulator-*'})
if($Serial){if($devices -notcontains $Serial){throw 'Selected phone is not connected and authorized'}}elseif($devices.Count -eq 1){$Serial=$devices[0]}elseif($devices.Count -eq 0){[pscustomobject]@{phoneConnected=$false;next='Connect your Android phone by USB, enable USB debugging, unlock the phone and approve this computer on the phone.'}|ConvertTo-Json;exit 2}else{throw 'Multiple phones are connected; use -Serial to select your own intended phone'}
$config=Get-Content -LiteralPath (Join-Path $dataDirectory 'setup.json') -Raw|ConvertFrom-Json
$publicCertificate=Join-Path $dataDirectory 'tls\cairn-local-ca.crt'
$buildFile=Join-Path $dataDirectory 'android\build.json'
if(-not (Test-Path -LiteralPath $buildFile)){throw 'Run build-local-android.ps1 first. No phone-wide CA installation is needed'}
if((Get-Item -LiteralPath $buildFile).Length -gt 8192){throw 'Local app build record is oversized'}
$build=Get-Content -LiteralPath $buildFile -Raw|ConvertFrom-Json
$apk=Join-Path $dataDirectory 'android\Cairn-Wallet-local.apk'
$expected=$build.apkSha256
if($build.format -ne 1 -or $build.network -ne 'regtest' -or $build.debugOnly -ne $true -or $build.apk -ne $apk -or $expected -notmatch '^[0-9a-f]{64}$'){throw 'Local app build record is invalid'}
if((Get-FileHash -LiteralPath $apk -Algorithm SHA256).Hash.ToLower() -ne $expected){throw 'Local APK differs from its build record; it has not been installed'}
$certificateHash=(Get-FileHash -LiteralPath $publicCertificate -Algorithm SHA256).Hash.ToLower()
if($certificateHash -ne $build.caSha256){throw 'Local CA changed; rebuild the app-only trust profile first'}
$model=(& $adb -s $Serial shell getprop ro.product.model).Trim()
$api=(& $adb -s $Serial shell getprop ro.build.version.sdk).Trim()
if([int]$api -lt 29){throw 'The application requires Android10/API29 or later'}
# Update acceptance comes only from this operator's private build history.
$existing=@(& $adb -s $Serial shell pm path org.cairn.wallet)
$install=$true
if($existing -match '^package:'){
    $paths=@($existing|Where-Object {$_ -match '^package:'})
    if($paths.Count -ne 1){throw 'An existing split installation needs a reviewed update path; it has not been changed'}
    $inspection=Join-Path $dataDirectory 'existing-phone-base.apk'
    & $adb -s $Serial pull $paths[0].Substring(8).Trim() $inspection|Out-Null
    if($LASTEXITCODE -ne 0){throw 'Cannot inspect existing application; it has not been changed'}
    $existingHash=(Get-FileHash -LiteralPath $inspection -Algorithm SHA256).Hash.ToLower()
    if($existingHash -eq $expected){$install=$false}else{
        if(@($build.acceptedPreviousApkSha256).Count -gt 8){throw 'Local APK update history exceeds its limit'}
        $known=@($build.acceptedPreviousApkSha256|Where-Object {$_ -match '^[0-9a-f]{64}$'})
        if($build.previousApkSha256 -match '^[0-9a-f]{64}$'){$known+=,$build.previousApkSha256}
        if($known -notcontains $existingHash){throw 'A different Cairn app is installed. Preserve its backup; no overwrite or uninstall was performed'}
        $toolEnvironment=Get-Content -LiteralPath (Join-Path $projectRoot 'var\mobile-toolchain\environment.json') -Raw|ConvertFrom-Json
        $env:JAVA_HOME=$toolEnvironment.javaHome
        $signer=Join-Path $toolEnvironment.sdkRoot 'build-tools\36.0.0\apksigner.bat'
        $oldSignature=@(& $signer verify --print-certs $inspection)
        if($LASTEXITCODE -ne 0){throw 'Installed app signature verification failed'}
        $newSignature=@(& $signer verify --print-certs $apk)
        if($LASTEXITCODE -ne 0){throw 'New app signature verification failed'}
        $oldDigest=@($oldSignature|Where-Object {$_ -match '^Signer #1 certificate SHA-256 digest:'})
        $newDigest=@($newSignature|Where-Object {$_ -match '^Signer #1 certificate SHA-256 digest:'})
        if($oldDigest.Count -ne 1 -or $newDigest.Count -ne 1 -or $oldDigest[0] -ne $newDigest[0]){throw 'App signing identity differs; no app data was changed'}
    }
}
if($install){
    & $adb -s $Serial install -r --no-streaming $apk
    if($LASTEXITCODE -ne 0){throw 'Android update failed; no uninstall or data clearing was attempted'}
}
$node=Join-Path $projectRoot 'var\runtime\node-v26.13.1-win-x64\node.exe'
$currentTransport=& $node (Join-Path $PSScriptRoot 'wifi.mjs') show $dataDirectory
if($LASTEXITCODE -ne 0){throw 'Current phone transport is not valid; no forwarding was configured'}
$currentTransport=$currentTransport|ConvertFrom-Json
if($currentTransport.mode -eq 'wifi' -and $currentTransport.address -notin @($build.trustHosts)){throw 'Rebuild the local APK for the current Wi-Fi address'}
$wireless=$currentTransport.mode -eq 'wifi'
$forwardingConfigured=$false
if(-not $wireless){
    & $adb -s $Serial reverse ('tcp:'+$config.httpsPort) ('tcp:'+$config.httpsPort)
    if($LASTEXITCODE -ne 0){throw 'USB gateway forwarding failed'}
    $forwardingConfigured=$true
}
& $adb -s $Serial shell am start -n 'org.cairn.wallet/.MainActivity'
if($LASTEXITCODE -ne 0){throw 'Phone app did not launch'}
[pscustomobject]@{phoneConnected=$true;model=$model;androidApi=[int]$api;appInstalledOrVerified=$true;apkSha256=$expected;gateway=$currentTransport.endpoint;usbForwardingConfigured=$forwardingConfigured;certificateFileSha256=$certificateHash;trustScope=$build.trustScope;next=$(if($wireless){'App update verified. Disconnect USB, join the same Wi-Fi and scan the desktop QR. No system CA is needed.'}else{'No phone-wide certificate is needed. Pair in Cairn with the desktop QR or code.'})}|ConvertTo-Json
