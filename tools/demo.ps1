param(
    [string]$Exe = 'dist/Cairn-Wallet-0.6.9/Windows/cairn-rust.exe',
    [ValidateRange(2,8)][int]$Nodes = 2,
    [ValidateRange(1,32)][int]$TransferRounds = 1
)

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
    if (!$line.Wait(15000) -or !$line.Result) { throw 'Demo node did not report startup. Check its error output.' }
    $ready = $line.Result | ConvertFrom-Json
    if (!$ready.ready -or !$ready.port) { throw 'Demo node did not report its peer port' }
    return [int]$ready.port
}

function Wait-Nodes([string[]]$Pending, [int]$Mempool, [string]$Tip = '') {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while ($timer.Elapsed.TotalSeconds -lt 30) {
        $Pending = @(foreach ($profile in $Pending) {
            $status = Invoke-Cairn $profile @('node','status')
            if ($status.mempool -ne $Mempool -or ($Tip -and $status.tip -cne $Tip)) { $profile }
        })
        if (!$Pending.Count) { return [math]::Round($timer.Elapsed.TotalMilliseconds,2) }
        Start-Sleep -Milliseconds 100
    }
    throw 'The demo nodes did not reach the expected tip and mempool size'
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
    for ($i = 2; $i -lt $Nodes; $i++) {
        $null = Start-DemoNode (Join-Path $sandbox "peer-$i") $port
    }
    $alice = (Invoke-Cairn $first @('wallet','create','--wallet',$miner) -Secret).address
    $bob = (Invoke-Cairn $second @('wallet','create','--wallet',$receiver) -Secret).address
    $null = Invoke-Cairn $first @('mine','local','--address',$alice,'--count','4')
    $tip = (Invoke-Cairn $first @('node','status')).tip
    $null = Wait-Nodes @($profiles.Keys) 0 $tip
    $list = @($profiles.Keys | Where-Object { $_ -cne $first })
    $startBytes = ($profiles.Keys | ForEach-Object { (Get-Item -LiteralPath (Join-Path $_ 'chain.redb')).Length } |
        Measure-Object -Sum).Sum
    $workloadTimer = [Diagnostics.Stopwatch]::StartNew()
    $maxWorkingSet = 0L
    $sendMs = [Collections.Generic.List[double]]::new()
    $blockMs = [Collections.Generic.List[double]]::new()
    $workingSetSamples = [Collections.Generic.List[long]]::new()
    $privateByteSamples = [Collections.Generic.List[long]]::new()
    for ($round = 0; $round -lt $TransferRounds; $round++) {
        $null = Invoke-Cairn $first @('tx','transfer','--wallet',$miner,'--address',$bob,
                                      '--amount','100000000','--fee','1000','--yes') -Secret
        $sendMs.Add((Wait-Nodes $list 1))
        $mined = Invoke-Cairn $first @('mine','local','--address',$alice)
        if ($mined.mined.Count -ne 1) { throw 'Expected exactly one mined block' }
        $tip = (Invoke-Cairn $first @('node','status')).tip
        $blockMs.Add((Wait-Nodes @($profiles.Keys) 0 $tip))
        $workingSet = 0L
        $privateBytes = 0L
        foreach ($process in $profiles.Values) {
            $process.Refresh()
            $workingSet += $process.WorkingSet64
            $privateBytes += $process.PrivateMemorySize64
        }
        $workingSetSamples.Add($workingSet)
        $privateByteSamples.Add($privateBytes)
        $maxWorkingSet = [math]::Max($maxWorkingSet,[long]$workingSet)
    }
    $workloadTimer.Stop()
    $endBytes = ($profiles.Keys | ForEach-Object { (Get-Item -LiteralPath (Join-Path $_ 'chain.redb')).Length } |
        Measure-Object -Sum).Sum
    $null = Invoke-Cairn $second @('wallet','backup','--wallet',$receiver,'--out',$backup)
    $recover = Invoke-Cairn $second @('wallet','restore','--wallet',$restored,'--file',$backup) -Secret
    $balance = Invoke-Cairn $second @('wallet','balance','--wallet',$restored)
    $history = Invoke-Cairn $second @('wallet','history','--wallet',$restored)
    $expectedGrains = ([long]$TransferRounds * 100000000).ToString([Globalization.CultureInfo]::InvariantCulture)
    if ($recover.address -cne $bob -or $balance.spendable -cne $expectedGrains -or $history.entries.Count -ne $TransferRounds) {
        throw 'Demo transfer and restored history did not agree'
    }
    foreach ($profile in $profiles.Keys) {
        $null = Invoke-Cairn $profile @('node','shutdown')
        if (!$profiles[$profile].WaitForExit(12000)) { throw 'Demo node shutdown timed out' }
        if (!(Invoke-Cairn $profile @('chain','verify')).verified) { throw 'Demo node replay failed' }
    }
    [ordered]@{network='regtest';nodes=$Nodes;height=(4 + $TransferRounds);tip=$tip;transferRounds=$TransferRounds;
        receiverSpendableGrains=$balance.spendable;historyEntries=$history.entries.Count;
        backupRestored=$true;allProfilesReplayed=$true;workloadSeconds=[math]::Round($workloadTimer.Elapsed.TotalSeconds,2);
        peerRelayPollMs=$sendMs;blockConvergencePollMs=$blockMs;
        aggregateWorkingSetSamplesBytes=$workingSetSamples;aggregatePrivateMemorySamplesBytes=$privateByteSamples;
        sampledPeakAggregateWorkingSetBytes=$maxWorkingSet;aggregateDatabaseBytes=$endBytes;
        aggregateDatabaseGrowthBytes=($endBytes - $startBytes)} | ConvertTo-Json -Depth 3
} finally {
    $password = $null
    foreach ($process in $profiles.Values) {
        if (!$process.HasExited) { $process.Kill(); $process.WaitForExit() }
        $process.Dispose()
    }
}
