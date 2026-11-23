param(
    [Parameter(Mandatory)][string]$Exe,
    [ValidateRange(100, 3000)][int]$Connections = 1500
)

$ErrorActionPreference = 'Stop'
$binary = (Resolve-Path -LiteralPath $Exe).Path
$profile = Join-Path (Get-Location).Path ('var/peer-churn-' + [Guid]::NewGuid().ToString('N'))
$common = @('--network', 'regtest', '--dir', $profile)
$start = [Diagnostics.ProcessStartInfo]::new($binary)
$start.UseShellExecute = $false
$start.CreateNoWindow = $true
$start.RedirectStandardOutput = $true
foreach ($item in (@('node', 'start', '--bind', '127.0.0.1', '--port', '0',
                     '--rpc-port', '0', '--allow-local') + $common)) {
    $start.ArgumentList.Add($item)
}

function Invoke-Node([string[]]$Command) {
    $reply = & $binary @Command @common
    if ($LASTEXITCODE) { throw "Churn check failed to run $($Command -join ' ')" }
    $reply | ConvertFrom-Json
}

function Connect-LocalPeer([int]$Port, [int]$TimeoutMilliseconds) {
    $client = [Net.Sockets.TcpClient]::new([Net.Sockets.AddressFamily]::InterNetwork)
    try {
        if (!$client.ConnectAsync([Net.IPAddress]::Loopback, $Port).Wait($TimeoutMilliseconds)) {
            $client.Dispose()
            return
        }
        return $client
    } catch {
        $client.Dispose()
        throw
    }
}

$child = [Diagnostics.Process]::Start($start)
$held = [Collections.Generic.List[Net.Sockets.TcpClient]]::new()
$samples = [Collections.Generic.List[long]]::new()
$handleSamples = [Collections.Generic.List[int]]::new()
$threadSamples = [Collections.Generic.List[int]]::new()
try {
    $line = $child.StandardOutput.ReadLineAsync()
    if (!$line.Wait(15000) -or !$line.Result) { throw 'Isolated node did not report startup' }
    $ready = $line.Result | ConvertFrom-Json
    if (!$ready.ready -or !$ready.port) { throw 'Node did not report its local peer port' }
    $tip = (Invoke-Node @('node', 'status')).tip
    $timer = [Diagnostics.Stopwatch]::StartNew()
    for ($i = 0; $i -lt 40; $i++) {
        $peer = Connect-LocalPeer $ready.port 150
        if ($peer) { $held.Add($peer) }
    }
    $opened = $held.Count
    if ($opened -lt 8) { throw 'Fewer than eight peers reached the test listener' }
    if ((Invoke-Node @('node', 'status')).tip -cne $tip) { throw 'Idle peers changed the active tip' }
    foreach ($peer in $held) { $peer.Dispose() }
    $held.Clear()
    $completed = 0
    $timedOut = 0
    $timeoutBudget = [Math]::Max(25, [int]($Connections / 20))
    while ($completed -lt $Connections) {
        $batch = [Math]::Min(100, $Connections - $completed)
        for ($i = 0; $i -lt $batch; $i++) {
            $peer = Connect-LocalPeer $ready.port 1000
            if ($peer) {
                $peer.Dispose()
                $completed++
            } else {
                $timedOut++
                if ($timedOut -gt $timeoutBudget) { throw 'Loopback churn exceeded its connection timeout budget' }
            }
            Start-Sleep -Milliseconds 12
        }
        Start-Sleep -Milliseconds 300
        if ((Invoke-Node @('node', 'status')).tip -cne $tip) { throw 'Peer churn changed the active tip' }
        $child.Refresh()
        $samples.Add($child.PrivateMemorySize64)
        $handleSamples.Add($child.HandleCount)
        $threadSamples.Add($child.Threads.Count)
    }
    Start-Sleep -Milliseconds 5000
    $child.Refresh()
    $afterIdle = $child.PrivateMemorySize64
    $handlesAfterIdle = $child.HandleCount
    $threadsAfterIdle = $child.Threads.Count
    $null = Invoke-Node @('node', 'shutdown')
    if (!$child.WaitForExit(15000) -or $child.ExitCode) { throw 'Node could not shut down after peer churn' }
    if (!(Invoke-Node @('chain', 'verify')).verified) { throw 'Chain replay failed after peer churn' }
    [ordered]@{
        network = 'regtest'
        loopbackOnly = $true
        stalledConnectionsAttempted = 40
        stalledConnectionsOpened = $opened
        connectionsCompleted = $completed
        churnConnectionTimeouts = $timedOut
        sampledPrivateBytes = $samples
        privateBytesAfterIdle = $afterIdle
        sampledHandles = $handleSamples
        handlesAfterIdle = $handlesAfterIdle
        sampledThreads = $threadSamples
        threadsAfterIdle = $threadsAfterIdle
        elapsedSeconds = [Math]::Round($timer.Elapsed.TotalSeconds, 2)
        tipUnchanged = $true
        orderlyShutdown = $true
        replayVerified = $true
    } | ConvertTo-Json -Depth 3
} finally {
    foreach ($peer in $held) { $peer.Dispose() }
    if (!$child.HasExited) { $child.Kill(); $child.WaitForExit() }
    $child.Dispose()
}
