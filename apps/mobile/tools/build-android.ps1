param([switch]$SignedRelease)
$ErrorActionPreference='Stop'
$projectDirectory=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..\..')).Path
$environmentPath=Join-Path $projectDirectory 'var\mobile-toolchain\environment.json'
if(Test-Path -LiteralPath $environmentPath){
    $toolEnvironment=Get-Content -LiteralPath $environmentPath -Raw | ConvertFrom-Json
    $env:JAVA_HOME=$toolEnvironment.javaHome
    $env:ANDROID_HOME=$toolEnvironment.sdkRoot
    $env:ANDROID_SDK_ROOT=$toolEnvironment.sdkRoot
    $env:GRADLE_USER_HOME=$toolEnvironment.gradleUserHome
    $env:ANDROID_USER_HOME=Join-Path $projectDirectory 'var\mobile-toolchain\android-user'
}
if(-not $env:JAVA_HOME -or -not $env:ANDROID_HOME){throw 'Install JDK21 and Android SDK36, or run install-android.ps1'}
if(-not $SignedRelease){
    foreach($name in @('CAIRN_UPLOAD_KEYSTORE','CAIRN_UPLOAD_STORE_PASSWORD','CAIRN_UPLOAD_KEY_ALIAS','CAIRN_UPLOAD_KEY_PASSWORD')){if([Environment]::GetEnvironmentVariable($name)){throw 'Signing environment is present; use -SignedRelease explicitly or clear it'}}
}
if($SignedRelease){
    foreach($name in @('CAIRN_UPLOAD_KEYSTORE','CAIRN_UPLOAD_STORE_PASSWORD','CAIRN_UPLOAD_KEY_ALIAS','CAIRN_UPLOAD_KEY_PASSWORD')){if(-not [Environment]::GetEnvironmentVariable($name)){throw ('Missing signing environment variable '+$name)}}
    if(-not (Test-Path -LiteralPath $env:CAIRN_UPLOAD_KEYSTORE -PathType Leaf)){throw 'Upload keystore file is missing'}
}
$env:Path=(Join-Path $env:JAVA_HOME 'bin')+';'+$env:Path
$runtime=Join-Path $projectDirectory 'var\runtime\node-v26.13.1-win-x64\node.exe'
$node=if(Test-Path -LiteralPath $runtime){$runtime}else{'node'}
Push-Location $projectDirectory
try{
    & $node apps/tools/build.mjs --mobile
    if($LASTEXITCODE -ne 0){throw 'Mobile web bundle failed'}
    & $node apps/mobile/tools/assets.mjs
    if($LASTEXITCODE -ne 0){throw 'Native assets failed'}
    Push-Location (Join-Path $projectDirectory 'apps')
    try{& $node node_modules/@capacitor/cli/bin/capacitor sync android;if($LASTEXITCODE -ne 0){throw 'Android sync failed'}}finally{Pop-Location}
    Push-Location (Join-Path $projectDirectory 'apps\mobile\android')
    try{& .\gradlew.bat --no-daemon --max-workers=2 :app:assembleDebug :app:bundleRelease :app:testDebugUnitTest :app:lintRelease :app:assembleDebugAndroidTest;if($LASTEXITCODE -ne 0){throw 'Android verification failed'}}finally{Pop-Location}
    $releaseDirectory=Join-Path $projectDirectory 'apps\release\mobile\0.3.1'
    New-Item -ItemType Directory -Path $releaseDirectory -Force | Out-Null
    Copy-Item -LiteralPath 'apps/mobile/android/app/build/outputs/apk/debug/app-debug.apk' -Destination (Join-Path $releaseDirectory 'Cairn-Wallet-0.3.1-android-debug.apk')
    $bundleName=if($SignedRelease){'Cairn-Wallet-0.3.1-android-upload.aab'}else{'Cairn-Wallet-0.3.1-android-unsigned.aab'}
    Copy-Item -LiteralPath 'apps/mobile/android/app/build/outputs/bundle/release/app-release.aab' -Destination (Join-Path $releaseDirectory $bundleName)
    if($SignedRelease){& $node apps/mobile/tools/verify-artifacts.mjs --signed}else{& $node apps/mobile/tools/verify-artifacts.mjs}
    if($LASTEXITCODE -ne 0){throw 'Artifact verification failed'}
}finally{Pop-Location}
