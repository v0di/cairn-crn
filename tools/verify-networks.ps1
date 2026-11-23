param([Parameter(Mandatory)][string]$Exe)

$ErrorActionPreference = 'Stop'
$binary = (Resolve-Path -LiteralPath $Exe).Path
$root = Join-Path (Get-Location).Path ('var/networks-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $root -Force | Out-Null
$password = [Convert]::ToHexString([Security.Cryptography.RandomNumberGenerator]::GetBytes(24))
$results = @()
$initialWork = @{regtest='16';testnet='256';mainnet='65536'}

foreach ($network in @('regtest','testnet','mainnet')) {
    $profile = Join-Path $root $network
    $wallet = Join-Path $root "$network.wallet"
    $common = @('--network',$network,'--dir',$profile)
    $start = [Diagnostics.ProcessStartInfo]::new($binary)
    $start.CreateNoWindow = $true
    $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $true
    foreach ($option in (@('node','start','--bind','127.0.0.1','--port','0','--rpc-port','0','--allow-local') + $common)) {
        $start.ArgumentList.Add($option)
    }
    $node = [Diagnostics.Process]::Start($start)
    $follower = $null
    $followerCommon = @('--network',$network,'--dir',(Join-Path $root "$network-follower"))
    try {
        $line = $node.StandardOutput.ReadLineAsync()
        if (!$line.Wait(15000) -or !$line.Result -or !($line.Result | ConvertFrom-Json).ready) {
            throw "$network did not start"
        }
        $primary = $line.Result | ConvertFrom-Json
        $genesis = & $binary node status @common | ConvertFrom-Json
        if ($LASTEXITCODE -or $genesis.network -cne $network -or $genesis.height -ne 0) {
            throw "$network did not report its genesis"
        }
        if ($genesis.nextBlockWork -cne $initialWork[$network]) {
            throw "$network reported unexpected work for its first block"
        }
        $created = $password | & $binary wallet create --wallet $wallet --password-stdin @common | ConvertFrom-Json
        if ($LASTEXITCODE -or !$created.address) { throw "$network could not create a wallet" }
        $miningClock = [Diagnostics.Stopwatch]::StartNew()
        $null = & $binary mine work --address $created.address --count 1 @common
        $miningClock.Stop()
        if ($LASTEXITCODE) { throw "$network mining did not finish" }
        $balance = & $binary wallet balance --wallet $wallet @common | ConvertFrom-Json
        if ($LASTEXITCODE -or $balance.confirmed -cne '5000000000' -or $balance.spendable -cne '0') {
            throw "$network wallet balance did not match the initial subsidy and maturity"
        }
        $status = & $binary node status @common | ConvertFrom-Json
        if ($LASTEXITCODE -or $status.height -ne 1 -or $status.tip -eq $genesis.tip) {
            throw "$network did not select an independently mined block"
        }
        $other = if ($network -eq 'regtest') { 'testnet' } else { 'regtest' }
        $null = & $binary node status --network $other --dir $profile 2>$null
        if (!$LASTEXITCODE) { throw "$network accepted a foreign administrative network" }
        $second = [Diagnostics.ProcessStartInfo]::new($binary)
        $second.CreateNoWindow = $true
        $second.UseShellExecute = $false
        $second.RedirectStandardOutput = $true
        foreach ($option in (@('node','start','--bind','127.0.0.1','--port','0','--rpc-port','0',
            '--allow-local','--connect-only','--peer',("localhost:" + $primary.port)) + $followerCommon)) {
            $second.ArgumentList.Add($option)
        }
        $follower = [Diagnostics.Process]::Start($second)
        $ready = $follower.StandardOutput.ReadLineAsync()
        if (!$ready.Wait(15000) -or !$ready.Result -or !($ready.Result | ConvertFrom-Json).ready) {
            throw "$network follower did not start"
        }
        $sync = [Diagnostics.Stopwatch]::StartNew()
        do {
            $followerStatus = & $binary node status @followerCommon | ConvertFrom-Json
            if ($LASTEXITCODE) { throw "$network follower status failed" }
            if ($followerStatus.tip -ceq $status.tip -and $followerStatus.connections -gt 0) { break }
            Start-Sleep -Milliseconds 200
        } while ($sync.ElapsedMilliseconds -lt 18000)
        if ($followerStatus.tip -cne $status.tip -or $followerStatus.connections -eq 0) {
            throw "$network follower failed to sync through its bootstrap peer"
        }
        $sync.Stop()
        $null = & $binary node shutdown @followerCommon
        if ($LASTEXITCODE -or !$follower.WaitForExit(2000)) { throw "$network follower did not shut down" }
        $followerReplay = & $binary chain verify @followerCommon | ConvertFrom-Json
        if ($LASTEXITCODE -or !$followerReplay.verified) { throw "$network follower failed replay" }
        $null = & $binary node shutdown @common
        if ($LASTEXITCODE -or !$node.WaitForExit(15000)) { throw "$network did not shut down" }
        $verified = & $binary chain verify @common | ConvertFrom-Json
        if ($LASTEXITCODE -or !$verified.verified) { throw "$network failed history replay" }
        $results += [ordered]@{network=$network;genesis=$genesis.tip;height=$status.height;
            firstBlockTarget=$genesis.nextTarget;firstBlockWork=$genesis.nextBlockWork;mineCommandMs=$miningClock.ElapsedMilliseconds;
            subsidyGrains=$balance.confirmed;crossNetworkRejected=$true;replayed=$verified.verified;
            followerSyncMs=$sync.ElapsedMilliseconds;followerReplayed=$followerReplay.verified}
    } finally {
        if ($follower) {
            if (!$follower.HasExited) {
                $null = & $binary node shutdown @followerCommon
                if (!$follower.WaitForExit(5000)) { $follower.Kill() }
            }
            $follower.Dispose()
        }
        if (!$node.HasExited) {
            $null = & $binary node shutdown @common
            if (!$node.WaitForExit(5000)) { $node.Kill() }
        }
        $node.Dispose()
    }
}
if (@($results.genesis | Select-Object -Unique).Count -ne 3) { throw 'Network genesis commitments collided' }
$results | ConvertTo-Json -Depth 4
