param(
    [Parameter(Mandatory)][string]$Executable,
    [Parameter(Mandatory)][string]$NewProfile,
    [ValidateRange(10, 60)][int]$TimeoutSeconds = 45
)

$ErrorActionPreference = 'Stop'
$binary = (Resolve-Path -LiteralPath $Executable).Path
$directory = [IO.Path]::GetFullPath($NewProfile, (Get-Location).ProviderPath)
if (Test-Path -LiteralPath $directory) { throw 'Use an unused test profile path' }
$info = [Diagnostics.ProcessStartInfo]::new($binary)
$info.UseShellExecute = $false
$info.RedirectStandardError = $true
foreach ($argument in @('--network','regtest','--data-dir',$directory,'--smoke-test')) {
    $info.ArgumentList.Add($argument)
}
$clock = [Diagnostics.Stopwatch]::StartNew()
$process = [Diagnostics.Process]::Start($info)
try {
    $stderr = $process.StandardError.ReadToEndAsync()
    $exited = $process.WaitForExit($TimeoutSeconds * 1000)
    $marker = Join-Path $directory 'startup-verified'
    $rendered = (Test-Path -LiteralPath $marker) -and (Get-Content -LiteralPath $marker) -ceq 'regtest locked; 12 dialog cycles'
    $clean = $exited -and $process.ExitCode -eq 0
    [ordered]@{
        workspaceRendered = $rendered
        authDialogCycles = if ($rendered) { 12 } else { 0 }
        cleanExit = $clean
        seconds = [Math]::Round($clock.Elapsed.TotalSeconds, 2)
        sha256 = (Get-FileHash -LiteralPath $binary).Hash.ToLowerInvariant()
        diagnosticBytes = if ($exited) { $stderr.Result.Length } else { $null }
    } | ConvertTo-Json
    if (!$rendered -or !$clean) { throw 'Desktop startup or shutdown failed' }
} finally {
    if (!$process.HasExited) { $process.Kill(); $process.WaitForExit() }
    $process.Dispose()
}
