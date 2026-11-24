param(
    [Parameter(Mandatory)][string]$Adb,
    [Parameter(Mandatory)][string]$Serial,
    [ValidateRange(1,5)][int]$ColdStarts = 2,
    [ValidateRange(3,30)][int]$WaitSeconds = 8
)

$ErrorActionPreference = 'Stop'
$device = $Serial
$package = 'org.cairn.wallet.rustdev'
$verified=0
for($attempt=1;$attempt -le $ColdStarts;$attempt++){
    & $adb -s $device shell am force-stop $package | Out-Null
    if($LASTEXITCODE){throw 'Could not prepare a cold start'}
    $launch=@(& $adb -s $device shell am start -W -n "$package/org.cairn.wallet.WalletActivity")
    if($LASTEXITCODE -or @($launch|Where-Object {$_.Trim() -eq 'Status: ok'}).Count -ne 1){throw 'Android refused the Cairn activity'}
    $pidAfterLaunch=(& $adb -s $device shell pidof $package | Out-String).Trim()
    if($LASTEXITCODE -or !$pidAfterLaunch){throw 'The Android process exited during launch'}
    Start-Sleep -Seconds $WaitSeconds
    $pidAfterWait=(& $adb -s $device shell pidof $package | Out-String).Trim()
    if($LASTEXITCODE -or $pidAfterWait -cne $pidAfterLaunch){throw 'The Android process did not survive after launch'}
    $foreground=@(& $adb -s $device shell dumpsys activity activities | Where-Object {
        $_ -match '(topResumedActivity|mResumedActivity)' -and $_.Contains("$package/org.cairn.wallet.WalletActivity")
    })
    if($LASTEXITCODE -or $foreground.Count -lt 1){throw 'The Cairn activity was not in the foreground'}
    $verified++
}
[pscustomobject]@{coldStartsVerified=$verified;foregroundAfterSecondsEach=$WaitSeconds}
