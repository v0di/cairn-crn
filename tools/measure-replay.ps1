param(
    [Parameter(Mandatory)][string]$ReplayExecutable,
    [Parameter(Mandatory)][string]$NewDatabase,
    [ValidateRange(1,8192)][int]$Blocks = 64
)
$ErrorActionPreference = 'Stop'
$start = [Diagnostics.ProcessStartInfo]::new((Resolve-Path -LiteralPath $ReplayExecutable).Path)
$start.UseShellExecute = $false
$start.RedirectStandardOutput = $true
$start.RedirectStandardError = $true
$start.ArgumentList.Add([IO.Path]::GetFullPath($NewDatabase))
$start.ArgumentList.Add($Blocks.ToString())
$process = [Diagnostics.Process]::Start($start)
try {
    $out = $process.StandardOutput.ReadToEndAsync()
    $err = $process.StandardError.ReadToEndAsync()
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $privateBytes = 0L
    $workingSet = 0L
    $threads = 0
    $handles = 0
    while (!$process.WaitForExit(100)) {
        if ($clock.Elapsed.TotalMinutes -gt 30) { $process.Kill(); throw 'Replay workload timed out' }
        $process.Refresh()
        $privateBytes = [Math]::Max($privateBytes, $process.PrivateMemorySize64)
        $workingSet = [Math]::Max($workingSet, $process.WorkingSet64)
        if ($IsWindows) {
            $threads = [Math]::Max($threads, $process.Threads.Count)
            $handles = [Math]::Max($handles, $process.HandleCount)
        }
    }
    if ($process.ExitCode) { throw $err.GetAwaiter().GetResult() }
    $data = $out.GetAwaiter().GetResult() | ConvertFrom-Json -AsHashtable
    $data['wall_seconds'] = [Math]::Round($clock.Elapsed.TotalSeconds, 3)
    $data['sampled_peak_private_bytes'] = $privateBytes
    $data['sampled_peak_working_set_bytes'] = $workingSet
    if ($IsWindows) {
        $data['sampled_peak_threads'] = $threads
        $data['sampled_peak_handles'] = $handles
    }
    $data | ConvertTo-Json -Depth 4
} finally { $process.Dispose() }
