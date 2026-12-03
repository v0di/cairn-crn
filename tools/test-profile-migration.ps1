param(
    [Parameter(Mandatory)][string]$Before,
    [Parameter(Mandatory)][string]$After,
    [switch]$SameDiskFormat
)
$ErrorActionPreference = 'Stop'
$old = (Resolve-Path -LiteralPath $Before).Path
$new = (Resolve-Path -LiteralPath $After).Path
$root = Split-Path -Parent $PSScriptRoot
$test = Join-Path $root ('var/migration-' + [Guid]::NewGuid().ToString('N').Substring(0,10))
New-Item -ItemType Directory -Path $test | Out-Null
$profileOld = Join-Path $test 'old'
$profileNew = Join-Path $test 'current'
$archive = Join-Path $test 'blocks'
$file = Join-Path $test 'alice.wallet'
$backup = Join-Path $test 'backup.wallet'
$restored = Join-Path $test 'restored.wallet'
$pass = [Convert]::ToHexString([Security.Cryptography.RandomNumberGenerator]::GetBytes(24))

function Call-Cairn([string]$Exe,[string[]]$Arguments,[switch]$Password) {
    $result = if ($Password) { $pass | & $Exe @Arguments } else { & $Exe @Arguments }
    if ($LASTEXITCODE -ne 0) { throw "Cairn operation failed: $($Arguments[0]) $($Arguments[1])" }
    $result | ConvertFrom-Json
}
function Start-Cairn([string]$Exe,[string]$Profile,[switch]$Phone) {
    $launch = [Diagnostics.ProcessStartInfo]::new($Exe)
    $launch.CreateNoWindow = $true
    $launch.UseShellExecute = $false
    $launch.RedirectStandardOutput = $true
    $options = @('node','start','--network','regtest','--dir',$Profile,'--port','0','--rpc-port','0','--allow-local')
    if ($Phone) { $options += @('--wallet-bind','127.0.0.1:0','--wallet-advertise','localhost:0') }
    foreach ($item in $options) { $launch.ArgumentList.Add($item) }
    $running = [Diagnostics.Process]::Start($launch)
    try {
        $line = $running.StandardOutput.ReadLineAsync()
        if (!$line.Wait(15000)) { throw 'Timed out waiting for the isolated node' }
        $ready = $line.Result | ConvertFrom-Json
        if (!$ready.ready -or ($Phone -and !$ready.walletPort)) { throw 'Missing readiness signal' }
        $running
    } catch {
        if (!$running.HasExited) { $running.Kill(); $running.WaitForExit() }
        throw
    }
}
function Stop-Cairn($Process,[string]$Exe,[string]$Profile) {
    $null = Call-Cairn $Exe @('node','shutdown','--network','regtest','--dir',$Profile)
    if (!$Process.WaitForExit(12000) -or $Process.ExitCode -ne 0) { throw 'Isolated node did not stop cleanly' }
}

$running = $null
try {
    $running = Start-Cairn $old $profileOld
    $created = Call-Cairn $old @('wallet','create','--network','regtest','--wallet',$file,'--password-stdin') -Password
    $null = Call-Cairn $old @('mine','local','--network','regtest','--dir',$profileOld,'--address',$created.address,'--count','4')
    $oldTip = Call-Cairn $old @('node','status','--network','regtest','--dir',$profileOld)
    Stop-Cairn $running $old $profileOld
    $null = Call-Cairn $old @('chain','export','--network','regtest','--dir',$profileOld,'--out',$archive)
    $null = Call-Cairn $old @('wallet','backup','--network','regtest','--wallet',$file,'--out',$backup)
    if ($SameDiskFormat) {
        $inPlace = Call-Cairn $new @('chain','verify','--network','regtest','--dir',$profileOld)
        if (!$inPlace.verified -or $inPlace.tip -cne $oldTip.tip) {
            throw 'Existing profile did not replay to the expected tip after upgrade'
        }
    } else {
        $refused = & $new node init --network regtest --dir $profileOld 2>&1
        if ($LASTEXITCODE -eq 0 -or ($refused -join ' ') -notmatch 'database-network-format-or-policy') {
            throw 'Current version failed to reject the previous database format'
        }
    }
    $import = Call-Cairn $new @('chain','import','--network','regtest','--dir',$profileNew,'--file',$archive)
    if ($import.state.tip -cne $oldTip.tip) { throw 'Imported tip differs from the original' }
    $verified = Call-Cairn $new @('chain','verify','--network','regtest','--dir',$profileNew)
    if (!$verified.verified) { throw 'Imported chain failed independent verification' }
    $recovered = Call-Cairn $new @('wallet','restore','--network','regtest','--wallet',$restored,'--file',$backup,'--password-stdin') -Password
    if ($recovered.address -cne $created.address) { throw 'Recovered key differs' }
    $running = Start-Cairn $new $profileNew -Phone
    $history = Call-Cairn $new @('wallet','history','--network','regtest','--dir',$profileNew,'--wallet',$restored)
    if ($history.entries.Count -ne 4) { throw 'Expected four historical coinbase entries' }
    $balance = Call-Cairn $new @('wallet','balance','--network','regtest','--dir',$profileNew,'--wallet',$restored)
    if ($balance.spendable -cne '10000000000') { throw 'Expected 100 spendable test CRN' }
    $endpoint = Call-Cairn $new @('wallet-endpoint','info','--network','regtest','--dir',$profileNew)
    if ($endpoint.network -ne 'regtest' -or $endpoint.address -cnotmatch '^localhost:[1-9][0-9]{0,4}$' -or
        $endpoint.fingerprint -cnotmatch '^[0-9a-f]{64}$') { throw 'Invalid wallet endpoint details' }
    Stop-Cairn $running $new $profileNew
    [ordered]@{blocks=$import.blocks;verified=$true;legacyProfileReadProtected=!$SameDiskFormat;
        existingProfileReplayed=[bool]$SameDiskFormat;walletAddressMatches=$true;
        confirmedHistory=$history.entries.Count;spendableGrains=$balance.spendable;cliWalletEndpoint=$true} | ConvertTo-Json
} finally {
    $pass = $null
    if ($running -and !$running.HasExited) { $running.Kill(); $running.WaitForExit() }
}
