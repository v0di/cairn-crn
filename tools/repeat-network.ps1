param(
    [Parameter(Mandatory)][string]$NetworkTest,
    [ValidateRange(1, 30)][int]$Repeats = 3
)

$ErrorActionPreference = 'Stop'
$NetworkTest = (Resolve-Path -LiteralPath $NetworkTest).Path
$processName = [IO.Path]::GetFileNameWithoutExtension($NetworkTest)
$testName = 'five_nodes_sync_mine_relay_and_reorganize_over_authenticated_transport'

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
        while (!$process.WaitForExit(200)) {
            if ($timer.Elapsed.TotalSeconds -gt 180) { throw "Network test $iteration exceeded 180 seconds" }
            $sample = @(Get-TestProcesses)
            $peakProcesses = [math]::Max($peakProcesses,$sample.Count)
            $peakWorking = [math]::Max($peakWorking,($sample | Measure-Object WorkingSet64 -Sum).Sum)
            $peakPrivate = [math]::Max($peakPrivate,($sample | Measure-Object PrivateMemorySize64 -Sum).Sum)
            $peakHandles = [math]::Max($peakHandles,($sample | Measure-Object HandleCount -Sum).Sum)
            $peakThreads = [math]::Max($peakThreads,($sample | ForEach-Object { $_.Threads.Count } | Measure-Object -Sum).Sum)
        }
        if ($process.ExitCode) { throw ($stdout.Result + $stderr.Result) }
        [ordered]@{
            run=$iteration
            seconds=[math]::Round($timer.Elapsed.TotalSeconds,3)
            peakProcessCount=$peakProcesses
            peakAggregateWorkingSetMiB=[math]::Round($peakWorking / 1MB,2)
            peakAggregatePrivateMiB=[math]::Round($peakPrivate / 1MB,2)
            peakAggregateHandles=$peakHandles
            peakAggregateThreads=$peakThreads
            passed=$true
        }
    } finally {
        if (!$process.HasExited) { $process.Kill($true); $process.WaitForExit() }
        $process.Dispose()
    }
}

[ordered]@{
    sampleIntervalMs=200
    scope='Windows Regtest fixture, test runner and up to six isolated nodes'
    testExecutableSha256=(Get-FileHash -LiteralPath $NetworkTest).Hash.ToLowerInvariant()
    runs=@($results)
} | ConvertTo-Json -Depth 4
