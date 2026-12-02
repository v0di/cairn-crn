param(
    [Parameter(Mandatory)][string]$Exe,
    [string]$PeerExe,
    [ValidateRange(15, 900)][int]$Seconds = 90
)
$ErrorActionPreference = 'Stop'
$binary = (Resolve-Path -LiteralPath $Exe).Path
$peerBinary = if ($PeerExe) { (Resolve-Path -LiteralPath $PeerExe).Path } else { $binary }
$root = Join-Path (Get-Location).Path ('var/stability-' + [Guid]::NewGuid().ToString('N'))
$nodes = @{}

function Invoke-Cairn([int]$Number, [string]$Action) {
    $profile = Join-Path $root "node-$Number"
    $reply = & $binary node $Action --network regtest --dir $profile
    if ($LASTEXITCODE) { throw "Local node status command failed: $Action" }
    $reply | ConvertFrom-Json
}

function Start-Node([int]$Number, [int]$Port, [int]$Bootstrap) {
    $profile = Join-Path $root "node-$Number"
    $nodeBinary = if ($Number -eq 2) { $peerBinary } else { $binary }
    $info = [Diagnostics.ProcessStartInfo]::new($nodeBinary)
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardError = $true
    $info.RedirectStandardOutput = $true
    $info.Environment['CAIRN_LOG_PEER_ERRORS'] = '1'
    $args = @('node','start','--network','regtest','--dir',$profile,'--bind','127.0.0.1',
              '--port',"$Port",'--rpc-port','0','--allow-local','--connect-only','--peer',"127.0.0.1:$Bootstrap")
    foreach ($arg in $args) { $info.ArgumentList.Add($arg) }
    $process = [Diagnostics.Process]::Start($info)
    $nodes[$Number] = @{
        Process = $process
        Ready = $process.StandardOutput.ReadLineAsync()
        Errors = $process.StandardError.ReadToEndAsync()
    }
}

function Get-LocalPorts([int]$Count) {
    $reservations = @()
    try {
        for ($i = 0; $i -lt $Count; $i++) {
            $listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
            $listener.Start()
            $reservations += $listener
            $listener.LocalEndpoint.Port
        }
    } finally {
        foreach ($listener in $reservations) { $listener.Stop() }
    }
}

function Wait-Ready {
    foreach ($node in $nodes.Values) {
        if (!$node.Ready.Wait(15000) -or !$node.Ready.Result) { throw 'Disposable node failed to start' }
    }
}

function Connected {
    $samples = @(1..2 | ForEach-Object { (Invoke-Cairn $_ 'status').connections })
    return $samples[0] -eq 1 -and $samples[1] -eq 1
}

function Wait-Connected {
    $timer = [Diagnostics.Stopwatch]::StartNew()
    while ($timer.Elapsed.TotalSeconds -lt 35) {
        if (Connected) { return [math]::Round($timer.Elapsed.TotalMilliseconds) }
        Start-Sleep -Milliseconds 200
    }
    throw 'The pair did not establish a connection'
}

$ports = @(Get-LocalPorts 2)
$logs = @()
try {
    Start-Node 1 $ports[0] $ports[1]
    Start-Node 2 $ports[1] $ports[0]
    Wait-Ready
    $initialMs = Wait-Connected
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $zero = 0
    $samples = 0
    $resources = @()
    while ($timer.Elapsed.TotalSeconds -lt $Seconds) {
        if (!(Connected)) { $zero++ }
        $samples++
        $cpu = 0.0
        $private = 0L
        $handles = 0
        foreach ($node in $nodes.Values) {
            $node.Process.Refresh()
            $cpu += $node.Process.TotalProcessorTime.TotalMilliseconds
            $private += $node.Process.PrivateMemorySize64
            $handles += $node.Process.HandleCount
        }
        $resources += [ordered]@{ cpuMs = $cpu; privateBytes = $private; handles = $handles }
        Start-Sleep -Seconds 1
    }
    $elapsed = [math]::Round($timer.Elapsed.TotalSeconds, 2)
    $null = Invoke-Cairn 2 'shutdown'
    if (!$nodes[2].Process.WaitForExit(15000)) { throw 'Peer did not shut down gracefully' }
    $logs += $nodes[2].Errors.Result -split "\r?\n"
    $nodes[2].Process.Dispose()
    $nodes.Remove(2)
    $lost = (Invoke-Cairn 1 'status').connections -eq 0
    Start-Node 2 $ports[1] $ports[0]
    Wait-Ready
    $recoveryMs = Wait-Connected
    foreach ($number in 1..2) { $null = Invoke-Cairn $number 'shutdown' }
    foreach ($node in $nodes.Values) {
        if (!$node.Process.WaitForExit(15000)) { throw 'Node failed to exit' }
        $logs += $node.Errors.Result -split "\r?\n"
    }
    [ordered]@{
        seconds = $elapsed
        mutuallyConfiguredPeers = 2
        mixedBinaries = ($peerBinary -ine $binary)
        connectionSamples = $samples
        samplesWithoutBothPeers = $zero
        firstConnectMs = $initialMs
        restartConnectMs = $recoveryMs
        shutdownObserved = $lost
        resources = @($resources[0], $resources[-1])
        diskBytes = ((Get-ChildItem -LiteralPath $root -Recurse -File | Measure-Object Length -Sum).Sum)
        sessionLog = @($logs | Where-Object { $_ })
    } | ConvertTo-Json -Depth 5
} finally {
    foreach ($node in $nodes.Values) {
        if (!$node.Process.HasExited) { $node.Process.Kill(); $node.Process.WaitForExit() }
        $node.Process.Dispose()
    }
}
