param(
    [Parameter(Mandatory)][string]$NetworkTest,
    [ValidateRange(1, 30)][int]$Repeats = 3,
    [string]$Evidence,
    [ValidateSet('FiveNodes', 'Endurance')][string]$Scenario = 'FiveNodes',
    [ValidateRange(30, 300)][int]$EnduranceSeconds = 90
)

$ErrorActionPreference = 'Stop'
$NetworkTest = (Resolve-Path -LiteralPath $NetworkTest).Path
$processName = [IO.Path]::GetFileNameWithoutExtension($NetworkTest)
$testName = if ($Scenario -eq 'Endurance') {
    'sustained_authenticated_sync_and_reconnect'
} else {
    'five_nodes_sync_mine_relay_and_reorganize_over_authenticated_transport'
}
if ($Evidence) {
    # Reserve a fresh evidence file rather than overwriting another run.
    New-Item -ItemType File -Path $Evidence | Out-Null
}

function Get-TestProcesses {
    Get-Process -Name $processName -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $NetworkTest }
}

$results = foreach ($iteration in 1..$Repeats) {
    if (@(Get-TestProcesses).Count) { throw 'Run this measurement without a concurrent instance of the same test binary' }
    $info = [Diagnostics.ProcessStartInfo]::new($NetworkTest)
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    foreach ($arg in '--exact',$testName) { $info.ArgumentList.Add($arg) }
    $deadline = 180
    if ($Scenario -eq 'Endurance') {
        $info.ArgumentList.Add('--ignored')
        $info.ArgumentList.Add('--nocapture')
        $info.Environment['CAIRN_ENDURANCE_SECONDS'] = $EnduranceSeconds.ToString()
        $deadline += $EnduranceSeconds
    }
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $process = [Diagnostics.Process]::Start($info)
    try {
        $stdout = $process.StandardOutput.ReadToEndAsync()
        $stderr = $process.StandardError.ReadToEndAsync()
        $peakWorking = 0
        $peakPrivate = 0
        $peakHandles = 0
        $peakThreads = 0
        $peakProcesses = 0
        $timedOut = $false
        while (!$process.WaitForExit(200)) {
            if ($timer.Elapsed.TotalSeconds -gt $deadline) {
                $timedOut = $true
                $process.Kill($true)
                $process.WaitForExit()
                break
            }
            $sample = @(Get-TestProcesses)
            $peakProcesses = [math]::Max($peakProcesses,$sample.Count)
            $peakWorking = [math]::Max($peakWorking,($sample | Measure-Object WorkingSet64 -Sum).Sum)
            $peakPrivate = [math]::Max($peakPrivate,($sample | Measure-Object PrivateMemorySize64 -Sum).Sum)
            $peakHandles = [math]::Max($peakHandles,($sample | Measure-Object HandleCount -Sum).Sum)
            $peakThreads = [math]::Max($peakThreads,($sample | ForEach-Object { $_.Threads.Count } | Measure-Object -Sum).Sum)
        }
        $fixture = $null
        if ($Scenario -eq 'Endurance' -and !$timedOut -and $process.ExitCode -eq 0) {
            $match = [regex]::Match($stderr.GetAwaiter().GetResult(), '(?m)^CAIRN_ENDURANCE (\{.*\})\s*$')
            if (!$match.Success) { throw 'The endurance fixture did not report a result' }
            $fixture = $match.Groups[1].Value | ConvertFrom-Json
        }
        $result = [ordered]@{
            run=$iteration
            seconds=[math]::Round($timer.Elapsed.TotalSeconds,3)
            peakProcessCount=$peakProcesses
            peakAggregateWorkingSetMiB=[math]::Round($peakWorking / 1MB,2)
            peakAggregatePrivateMiB=[math]::Round($peakPrivate / 1MB,2)
            peakAggregateHandles=$peakHandles
            peakAggregateThreads=$peakThreads
            fixture=$fixture
            passed=(!$timedOut -and $process.ExitCode -eq 0)
            exitCode=$process.ExitCode
            timedOut=$timedOut
            diagnostics=if ($timedOut -or $process.ExitCode) { $stdout.Result + $stderr.Result }
        }
        if ($Evidence) { $result | ConvertTo-Json -Compress | Add-Content -LiteralPath $Evidence }
        $result
    } finally {
        if (!$process.HasExited) { $process.Kill($true); $process.WaitForExit() }
        $process.Dispose()
    }
}

[ordered]@{
    sampleIntervalMs=200
    scope=if ($Scenario -eq 'Endurance') {
        'Windows Regtest endurance fixture, two isolated nodes in the test process'
    } else {
        'Windows Regtest fixture, test runner and up to six isolated nodes'
    }
    testExecutableSha256=(Get-FileHash -LiteralPath $NetworkTest).Hash.ToLowerInvariant()
    runs=@($results)
} | ConvertTo-Json -Depth 4
if ($results | Where-Object { !$_.passed }) { throw 'One or more measured network runs failed. See the per-run diagnostics.' }
