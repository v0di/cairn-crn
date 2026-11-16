param([string]$BuildRoot = (Join-Path $PSScriptRoot '..\..\..'), [int]$BootTimeoutSeconds = 600)
$ErrorActionPreference='Stop'
$projectRoot=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..\..\..')).Path
$buildDirectory=(Resolve-Path -LiteralPath $BuildRoot).Path
if($buildDirectory -ne $projectRoot -and -not $buildDirectory.StartsWith($projectRoot+'\var\')){throw 'Test build must be the project or an isolated checkout under var'}
$environment=Get-Content -LiteralPath (Join-Path $projectRoot 'var\mobile-toolchain\environment.json') -Raw|ConvertFrom-Json
$env:JAVA_HOME=$environment.javaHome
$env:ANDROID_HOME=$environment.sdkRoot
$env:ANDROID_SDK_ROOT=$environment.sdkRoot
$env:GRADLE_USER_HOME=$environment.gradleUserHome
$env:ANDROID_USER_HOME=Join-Path $buildDirectory 'var\mobile-toolchain\android-user'
$env:ANDROID_AVD_HOME=Join-Path $projectRoot 'var\mobile-toolchain\avds'
$adb=Join-Path $environment.sdkRoot 'platform-tools\adb.exe'
$emulator=Join-Path $environment.sdkRoot 'emulator\emulator.exe'
$image=Join-Path $environment.sdkRoot 'system-images\android-36\google_apis\x86_64'
if(-not (Test-Path -LiteralPath (Join-Path $image 'package.xml'))){throw 'Install system-images/android-36/google_apis/x86_64 with the current Android CLI first'}
$name='CairnNativeSmoke'
$serial='emulator-5576'
foreach($port in @(5576,5577)){
    $listener=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,$port)
    try{$listener.Start()}finally{$listener.Stop()}
}
$directory=Join-Path $env:ANDROID_AVD_HOME ($name+'.avd')
if((Test-Path -LiteralPath $directory) -and -not (Test-Path -LiteralPath (Join-Path $directory '.cairn-owned-test-avd'))){throw 'AVD path already contains unrelated data'}
New-Item -ItemType Directory -Path $directory -Force|Out-Null
[IO.File]::WriteAllText((Join-Path $directory '.cairn-owned-test-avd'),'Cairn isolated native development tests v1')
$config=@"
AvdId=$name
avd.ini.encoding=UTF-8
avd.ini.displayname=Cairn native isolated test
image.sysdir.1=$image\
abi.type=x86_64
tag.id=google_apis
target=android-36
hw.cpu.arch=x86_64
hw.cpu.ncore=2
hw.ramSize=2048
hw.lcd.width=390
hw.lcd.height=844
hw.lcd.density=160
hw.keyboard=yes
hw.gpu.enabled=yes
hw.gpu.mode=swiftshader
disk.dataPartition.size=2G
showDeviceFrame=no
skin.dynamic=yes
PlayStore.enabled=false
fastboot.forceColdBoot=yes
"@
[IO.File]::WriteAllText((Join-Path $directory 'config.ini'),$config.Replace("`r`n","`n"),[Text.UTF8Encoding]::new($false))
[IO.File]::WriteAllText((Join-Path $env:ANDROID_AVD_HOME ($name+'.ini')),("avd.ini.encoding=UTF-8`npath=$directory`ntarget=android-36`n"),[Text.UTF8Encoding]::new($false))
$evidence=Join-Path $projectRoot 'evidence\mobile'
New-Item -ItemType Directory -Path $evidence -Force|Out-Null
$process=$null
$result=[ordered]@{serial=$serial;softwareEmulation=$true;physicalDevice=$false;booted=$false;instrumentationPassed=$false}
try{
    $process=Start-Process -FilePath $emulator -ArgumentList @('-avd',$name,'-port','5576','-accel','off','-no-window','-no-audio','-no-boot-anim','-no-snapshot','-gpu','swiftshader','-feature','-Vulkan','-memory','2048','-cores','2','-no-metrics') -WindowStyle Hidden -PassThru -RedirectStandardOutput (Join-Path $evidence 'emulator-stdout.log') -RedirectStandardError (Join-Path $evidence 'emulator-stderr.log')
    $started=[Diagnostics.Stopwatch]::StartNew()
    while($started.Elapsed.TotalSeconds -lt $BootTimeoutSeconds){
        if($process.HasExited){throw ('Emulator exited before boot, exit '+$process.ExitCode)}
        $boot=& $adb -s $serial shell getprop sys.boot_completed 2>$null
        if($boot -eq '1'){$result.booted=$true;break}
        Start-Sleep -Seconds 5
    }
    if(-not $result.booted){throw 'Software emulator did not finish booting within its test budget'}
    $result.bootSeconds=[Math]::Round($started.Elapsed.TotalSeconds,2)
    & $adb -s $serial shell dumpsys webviewupdate *> (Join-Path $evidence 'emulator-webview.log')
    $env:ANDROID_SERIAL=$serial
    $devices=@(& $adb devices | Select-Object -Skip 1 | Where-Object {$_ -match '\S+\s+(device|offline|unauthorized)'})
    if($devices | Where-Object {($_ -split '\s+')[0] -ne $serial}){throw 'Other devices are attached; native tests require an isolated emulator environment'}
    & (Join-Path $buildDirectory 'apps\mobile\android\gradlew.bat') -p (Join-Path $buildDirectory 'apps\mobile\android') :app:connectedDebugAndroidTest --no-daemon --max-workers=2 *> (Join-Path $evidence 'android-instrumentation.log')
    if($LASTEXITCODE -ne 0){throw 'Actual Android instrumentation failed; inspect android-instrumentation.log'}
    $result.instrumentationPassed=$true
    & $adb -s $serial shell am start -n 'org.cairn.wallet/.MainActivity' *> (Join-Path $evidence 'emulator-launch.log')
    Start-Sleep -Seconds 5
    $startInfo=[Diagnostics.ProcessStartInfo]::new($adb)
    foreach($argument in @('-s',$serial,'exec-out','screencap','-p')){$startInfo.ArgumentList.Add($argument)}
    $startInfo.UseShellExecute=$false;$startInfo.CreateNoWindow=$true;$startInfo.RedirectStandardOutput=$true
    $capture=[Diagnostics.Process]::Start($startInfo)
    $output=[IO.File]::Create((Join-Path $evidence 'android-emulator-native.png'))
    try{$capture.StandardOutput.BaseStream.CopyTo($output)}finally{$output.Dispose()}
    $capture.WaitForExit()
    if($capture.ExitCode -ne 0){throw 'Native screenshot capture failed'}
}catch{
    $result.error=$_.Exception.Message
    throw
}finally{
    try {
        if($process -and -not $process.HasExited){$process.Kill($true);[void]$process.WaitForExit(5000)}
    } catch { $result.cleanupError=$_.Exception.Message }
    $result|ConvertTo-Json|Set-Content -LiteralPath (Join-Path $evidence 'emulator-result.json') -Encoding utf8NoBOM
}
if($result.cleanupError){throw 'Owned emulator cleanup failed; inspect emulator-result.json'}