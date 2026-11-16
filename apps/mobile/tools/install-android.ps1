param([string]$ProjectDirectory = (Join-Path $PSScriptRoot '..\..\..'))
$ErrorActionPreference = 'Stop'
$projectRoot = (Resolve-Path -LiteralPath $ProjectDirectory).Path
$toolsRoot = Join-Path $projectRoot 'var\mobile-toolchain'
$evidenceRoot = Join-Path $projectRoot 'evidence\mobile'
New-Item -ItemType Directory -Path $toolsRoot,$evidenceRoot -Force | Out-Null
$lockFile = Join-Path $projectRoot 'apps\mobile\toolchain.lock.json'
if (-not (Test-Path -LiteralPath $lockFile)) { throw 'Missing committed native toolchain lock; do not choose unreviewed latest tools' }
$lock = Get-Content -LiteralPath $lockFile -Raw | ConvertFrom-Json
function Get-VerifiedArchive([string]$Url,[string]$File,[string]$Algorithm,[string]$Expected) {
    if (-not (Test-Path -LiteralPath $File)) {
        Write-Output ('Downloading ' + [System.IO.Path]::GetFileName($File))
        Invoke-WebRequest -Uri $Url -OutFile ($File + '.partial')
        if ((Get-FileHash -LiteralPath ($File + '.partial') -Algorithm $Algorithm).Hash -ne $Expected) { throw 'Download checksum mismatch' }
        Move-Item -LiteralPath ($File + '.partial') -Destination $File
    }
    if ((Get-FileHash -LiteralPath $File -Algorithm $Algorithm).Hash -ne $Expected) { throw 'Cached archive checksum mismatch' }
}
$jdkZip=Join-Path $toolsRoot 'temurin21.zip'
Get-VerifiedArchive $lock.jdk.url $jdkZip 'SHA256' $lock.jdk.sha256
$jdkRoot=Join-Path $toolsRoot 'jdk'
if (-not (Test-Path -LiteralPath $jdkRoot)) { New-Item -ItemType Directory -Path $jdkRoot | Out-Null; & tar.exe -xf $jdkZip -C $jdkRoot; if($LASTEXITCODE -ne 0){throw 'JDK extraction failed'} }
$javaDirectory=(Get-ChildItem -LiteralPath $jdkRoot -Directory | Select-Object -First 1).FullName
$env:JAVA_HOME=$javaDirectory
$env:Path=(Join-Path $javaDirectory 'bin')+';'+$env:Path
$sdkRoot=Join-Path $toolsRoot 'android-sdk'
New-Item -ItemType Directory -Path $sdkRoot -Force | Out-Null
$toolsZip=Join-Path $toolsRoot 'android-commandline.zip'
$algorithm=if($lock.androidCommandLine.algorithm -eq 'sha1'){'SHA1'}else{'SHA256'}
Get-VerifiedArchive $lock.androidCommandLine.url $toolsZip $algorithm $lock.androidCommandLine.checksum
$commandRoot=Join-Path $sdkRoot 'cmdline-tools\latest'
if (-not (Test-Path -LiteralPath $commandRoot)) {
    $extractRoot=Join-Path $toolsRoot 'commandline-extracted'
    New-Item -ItemType Directory -Path $extractRoot -Force | Out-Null
    & tar.exe -xf $toolsZip -C $extractRoot
    if($LASTEXITCODE -ne 0){throw 'Android tools extraction failed'}
    New-Item -ItemType Directory -Path (Join-Path $sdkRoot 'cmdline-tools') -Force | Out-Null
    $moveSource=(Resolve-Path -LiteralPath (Join-Path $extractRoot 'cmdline-tools')).Path
    $moveTarget=[System.IO.Path]::GetFullPath($commandRoot)
    if(-not $moveSource.StartsWith($toolsRoot+'\') -or -not $moveTarget.StartsWith($toolsRoot+'\')){throw 'Tools move escaped workspace'}
    Move-Item -LiteralPath $moveSource -Destination $moveTarget
}
$env:ANDROID_HOME=$sdkRoot
$env:ANDROID_SDK_ROOT=$sdkRoot
$env:ANDROID_USER_HOME=Join-Path $toolsRoot 'android-user'
$env:GRADLE_USER_HOME=Join-Path $toolsRoot 'gradle'
New-Item -ItemType Directory -Path $env:ANDROID_USER_HOME,$env:GRADLE_USER_HOME -Force | Out-Null
$androidTool=Join-Path $commandRoot 'bin\android.exe'
$cliVersionOutput=& $androidTool --no-metrics --sdk=$sdkRoot --version
if($LASTEXITCODE -ne 0){throw 'Official Android CLI bootstrap failed'}
$cliVersion=@($cliVersionOutput | Where-Object {$_ -match '^\d+\.\d+\.\d+$'}) | Select-Object -Last 1
$cliBinary=Join-Path $env:ANDROID_USER_HOME 'bin\android-cli.exe'
if($cliVersion -ne $lock.androidCli.version -or -not (Test-Path -LiteralPath $cliBinary)){throw 'Android CLI version differs from committed lock'}
if((Get-FileHash -LiteralPath $cliBinary -Algorithm SHA256).Hash -ne $lock.androidCli.sha256){throw 'Android CLI digest differs from committed lock'}
$installLog=Join-Path $evidenceRoot 'sdk-install.log'
Set-Content -LiteralPath $installLog -Value 'Current Android CLI, metrics disabled, one version-pinned package per command.' -Encoding utf8NoBOM
foreach($package in $lock.packages){
    $version=$lock.packageVersions.$package
    if(-not $version){throw ('Missing locked package revision: '+$package)}
    @('y')*100 | & $androidTool --no-metrics --sdk=$sdkRoot sdk install ($package+'@'+$version) *>> $installLog
    if($LASTEXITCODE -ne 0){throw ('SDK installation failed: '+$package)}
    $packageDirectory=Join-Path $sdkRoot $package.Replace('/',[IO.Path]::DirectorySeparatorChar)
    $metadata=Join-Path $packageDirectory 'package.xml'
    if(-not (Test-Path -LiteralPath $metadata)){throw ('SDK returned without installing '+$package)}
    $document=[System.Xml.XmlDocument]::new();$document.XmlResolver=$null;$document.Load($metadata)
    $revision=$document.SelectSingleNode("//*[local-name()='localPackage']/*[local-name()='revision']")
    if(-not $revision){throw ('Missing installed SDK revision: '+$package)}
    $parts=@('major','minor','micro') | ForEach-Object { $node=$revision.SelectSingleNode("./*[local-name()='$_']");if($node){$node.InnerText}else{'0'} }
    if(($parts -join '.') -ne $version){throw ('Installed SDK revision differs: '+$package)}
}
[pscustomobject]@{javaHome=$javaDirectory;sdkRoot=$sdkRoot;gradleUserHome=$env:GRADLE_USER_HOME;jdkVersion=$lock.jdk.version} | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $toolsRoot 'environment.json') -Encoding utf8NoBOM
$bundleLockPath=Join-Path $projectRoot 'apps\mobile\bundletool.lock.json'
if(Test-Path -LiteralPath $bundleLockPath){$bundleLock=Get-Content -LiteralPath $bundleLockPath -Raw | ConvertFrom-Json;Get-VerifiedArchive $bundleLock.url (Join-Path $toolsRoot 'bundletool.jar') 'SHA256' $bundleLock.sha256}
& (Join-Path $javaDirectory 'bin\java.exe') -version
Write-Output ('Android SDK ready at ' + $sdkRoot)


