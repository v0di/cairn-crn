param(
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$Archive,
    [ValidateRange(16,1000)][int]$Blocks = 96,
    [ValidateRange(1,4)][int]$Sources = 1,
    [switch]$CreateFixture
)

$ErrorActionPreference = 'Stop'
$exePath = (Resolve-Path -LiteralPath $Exe).ProviderPath
$archivePath = [IO.Path]::GetFullPath($Archive, (Get-Location).ProviderPath)
$root = Join-Path ([IO.Path]::GetTempPath()) ('cairn-sync-' + [Guid]::NewGuid().ToString('N'))
$nodes = @{}

function Call-Node([string]$Profile, [string[]]$Command) {
    $out = & $exePath @Command --network regtest --dir $Profile
    if ($LASTEXITCODE) { throw "Cairn $($Command[0]) $($Command[1]) failed" }
    $out | ConvertFrom-Json
}

function Start-Node([string]$Profile, [string[]]$Seeds) {
    $info = [Diagnostics.ProcessStartInfo]::new($exePath)
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.Environment['CAIRN_LOG_PEER_ERRORS'] = '1'
    foreach ($flag in @('node','start','--network','regtest','--dir',$Profile,'--bind','127.0.0.1','--port','0','--rpc-port','0','--allow-local')) {
        $info.ArgumentList.Add($flag)
    }
    if ($Seeds.Count) { $info.ArgumentList.Add('--connect-only') }
    foreach ($seed in $Seeds) { $info.ArgumentList.Add('--peer'); $info.ArgumentList.Add($seed) }
    $process = [Diagnostics.Process]::Start($info)
    $node = @{ process=$process; trace=$process.StandardError.ReadToEndAsync() }
    $nodes[$Profile] = $node
    $ready = $process.StandardOutput.ReadLineAsync()
    if (!$ready.Wait(15000) -or !$ready.Result) { throw 'Node startup timed out' }
    $details = $ready.Result | ConvertFrom-Json
    if (!$details.ready -or !$details.port) { throw 'Missing startup port' }
    "127.0.0.1:$($details.port)"
}

function Stop-Node([string]$Profile) {
    $node = $nodes[$Profile]
    $null = Call-Node $Profile @('node','shutdown')
    if (!$node.process.WaitForExit(12000) -or $node.process.ExitCode -ne 0) { throw 'Node failed orderly shutdown' }
}

try {
    if ($CreateFixture) {
        if (Test-Path -LiteralPath $archivePath) { throw 'Fixture destination already exists' }
        $seedProfile = Join-Path $root 'fixture'
        $null = Start-Node $seedProfile @()
        $password = [Convert]::ToHexString([Security.Cryptography.RandomNumberGenerator]::GetBytes(24))
        $fixtureWallet = $password | & $exePath wallet create --network regtest --wallet (Join-Path $root 'fixture.wallet') --password-stdin | ConvertFrom-Json
        $password = $null
        if ($LASTEXITCODE -or !$fixtureWallet.address) { throw 'Fixture wallet creation failed' }
        $address = $fixtureWallet.address
        for ($remaining = $Blocks; $remaining -gt 0; $remaining -= $batch) {
            $batch = [Math]::Min(100,$remaining)
            $mined = Call-Node $seedProfile @('mine','local','--address',$address,'--count',"$batch")
            if ($mined.mined.Count -ne $batch) { throw 'Incomplete fixture mining' }
        }
        Stop-Node $seedProfile
        $null = Call-Node $seedProfile @('chain','export','--out',$archivePath)
    }
    $seeds = @()
    $expected = $null
    # Sources use equivalent archives and accept inbound loopback peers.
    for ($i = 0; $i -lt $Sources; $i++) {
        $profile = Join-Path $root "source-$i"
        $loaded = Call-Node $profile @('chain','import','--file',$archivePath)
        if ($loaded.state.height -ne $Blocks) { throw 'Unexpected fixture height' }
        if ($expected -and $expected -cne $loaded.state.tip) { throw 'Sources have different tips' }
        $expected = $loaded.state.tip
        $seeds += Start-Node $profile @()
    }
    $follower = Join-Path $root 'follower'
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $null = Start-Node $follower $seeds
    $process = $nodes[$follower].process
    $peak = 0L
    $samples = 0
    $privateTotal = 0.0
    $rpcMax = 0.0
    do {
        $call = [Diagnostics.Stopwatch]::StartNew()
        $status = Call-Node $follower @('node','status')
        $rpcMax = [math]::Max($rpcMax,$call.Elapsed.TotalMilliseconds)
        $process.Refresh()
        $peak = [math]::Max($peak,$process.WorkingSet64)
        $privateTotal += $process.PrivateMemorySize64
        $samples++
        if ($status.tip -ceq $expected) { break }
        Start-Sleep -Milliseconds 100
    } while ($clock.Elapsed.TotalSeconds -lt 90)
    $clock.Stop()
    if ($status.tip -cne $expected) { throw 'Follower did not reach the fixture tip' }
    $cpu = $process.TotalProcessorTime.TotalMilliseconds
    $handles = $process.HandleCount
    $bytes = (Get-Item -LiteralPath (Join-Path $follower 'chain.redb')).Length
    foreach ($profile in @($nodes.Keys)) {
        if (!$nodes[$profile].process.HasExited) { Stop-Node $profile }
    }
    if (!(Call-Node $follower @('chain','verify')).verified) { throw 'Follower replay failed' }
    [ordered]@{ blocks=$Blocks; sources=$Sources; tip=$expected; elapsedMs=$clock.Elapsed.TotalMilliseconds;
        validatedBlocksPerSecond=$Blocks/$clock.Elapsed.TotalSeconds; followerCpuMs=$cpu;
        followerPeakWorkingSetBytes=$peak; followerAveragePrivateBytes=$privateTotal/$samples;
        followerHandles=$handles; followerDbBytes=$bytes; maxSampleStatusMs=$rpcMax;
        peerTraffic=$status.peerTraffic; verified=$true } | ConvertTo-Json -Depth 4
} finally {
    foreach ($node in $nodes.Values) {
        if (!$node.process.HasExited) { $node.process.Kill(); $node.process.WaitForExit() }
        $node.process.Dispose()
    }
}
