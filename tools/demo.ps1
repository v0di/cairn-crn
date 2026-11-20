param([string]$Exe = 'dist/Cairn-Rust-0.3-windows-x64/cairn-rust.exe')

$ErrorActionPreference = 'Stop'
$binary = (Resolve-Path -LiteralPath $Exe).Path
$sandbox = Join-Path (Get-Location).Path ('var/demo-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $sandbox -Force | Out-Null
$password = [Convert]::ToHexString([Security.Cryptography.RandomNumberGenerator]::GetBytes(24))
$profiles = @{}

function Invoke-Cairn([string]$Profile, [string[]]$Arguments, [switch]$Secret) {
    $options = @($Arguments) + @('--network','regtest','--dir',$Profile)
    if ($Secret) { $options += '--password-stdin'; $response = $password | & $binary @options }
    else { $response = & $binary @options }
    if ($LASTEXITCODE -ne 0) { throw "Demo command failed: $($Arguments[0]) $($Arguments[1])" }
    $response | ConvertFrom-Json
}

function Start-DemoNode([string]$Profile, [int]$Neighbor = 0) {
    $start = [Diagnostics.ProcessStartInfo]::new($binary)
    $start.CreateNoWindow = $true
    $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $true
    $options = @('node','start','--network','regtest','--dir',$Profile,'--bind','127.0.0.1',
                 '--port','0','--rpc-port','0','--allow-local')
    if ($Neighbor) { $options += @('--peer',"127.0.0.1:$Neighbor") }
    foreach ($item in $options) { $start.ArgumentList.Add($item) }
    $process = [Diagnostics.Process]::Start($start)
    $profiles[$Profile] = $process
    $line = $process.StandardOutput.ReadLineAsync()
    if (!$line.Wait(15000)) { throw 'Demo node did not start' }
    $ready = $line.Result | ConvertFrom-Json
    if (!$ready.ready -or !$ready.port) { throw 'Demo node did not report its peer port' }
    return [int]$ready.port
}

function Wait-Tip([string]$Profile, [string]$Tip) {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while ($timer.Elapsed.TotalSeconds -lt 30) {
        if ((Invoke-Cairn $Profile @('node','status')).tip -ceq $Tip) { return }
        Start-Sleep -Milliseconds 200
    }
    throw 'The demo node did not reach the expected tip'
}

try {
    $first = Join-Path $sandbox 'primary'
    $second = Join-Path $sandbox 'peer'
    $miner = Join-Path $sandbox 'miner.wallet'
    $receiver = Join-Path $sandbox 'receiver.wallet'
    $backup = Join-Path $sandbox 'backup.wallet'
    $restored = Join-Path $sandbox 'restored.wallet'
    $port = Start-DemoNode $first
    $null = Start-DemoNode $second $port
    $alice = (Invoke-Cairn $first @('wallet','create','--wallet',$miner) -Secret).address
    $bob = (Invoke-Cairn $second @('wallet','create','--wallet',$receiver) -Secret).address
    $null = Invoke-Cairn $first @('mine','local','--address',$alice,'--count','4')
    $null = Invoke-Cairn $first @('tx','transfer','--wallet',$miner,'--address',$bob,
                                  '--amount','100000000','--fee','1000','--yes') -Secret
    $null = Invoke-Cairn $first @('mine','local','--address',$alice)
    $tip = (Invoke-Cairn $first @('node','status')).tip
    Wait-Tip $second $tip
    $null = Invoke-Cairn $second @('wallet','backup','--wallet',$receiver,'--out',$backup)
    $recover = Invoke-Cairn $second @('wallet','restore','--wallet',$restored,'--file',$backup) -Secret
    $balance = Invoke-Cairn $second @('wallet','balance','--wallet',$restored)
    $history = Invoke-Cairn $second @('wallet','history','--wallet',$restored)
    if ($recover.address -cne $bob -or $balance.spendable -cne '100000000' -or $history.entries.Count -ne 1) {
        throw 'Demo transfer and restored history did not agree'
    }
    foreach ($profile in $profiles.Keys) {
        $null = Invoke-Cairn $profile @('node','shutdown')
        if (!$profiles[$profile].WaitForExit(12000)) { throw 'Demo node shutdown timed out' }
        if (!(Invoke-Cairn $profile @('chain','verify')).verified) { throw 'Demo node replay failed' }
    }
    [ordered]@{network='regtest';nodes=2;height=5;tip=$tip;
        receiverSpendableGrains=$balance.spendable;historyEntries=$history.entries.Count;
        backupRestored=$true;bothProfilesReplayed=$true} | ConvertTo-Json
} finally {
    $password = $null
    foreach ($process in $profiles.Values) {
        if (!$process.HasExited) { $process.Kill(); $process.WaitForExit() }
        $process.Dispose()
    }
}
