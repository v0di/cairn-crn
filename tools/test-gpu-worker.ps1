param([Parameter(Mandatory)][string]$WalletExe)
$ErrorActionPreference = 'Stop'
$binary = (Resolve-Path -LiteralPath $WalletExe).Path

function Start-Worker {
    $options = [Diagnostics.ProcessStartInfo]::new($binary)
    $options.ArgumentList.Add('--cairn-gpu-worker')
    $options.UseShellExecute = $false
    $options.CreateNoWindow = $true
    $options.RedirectStandardInput = $true
    $options.RedirectStandardOutput = $true
    [Diagnostics.Process]::Start($options)
}

function Read-Bytes([IO.Stream]$Stream, [int]$Count, [Diagnostics.Stopwatch]$Timer, [int]$Timeout) {
    $answer = [byte[]]::new($Count)
    for ($offset = 0; $offset -lt $Count;) {
        $read = $Stream.ReadAsync($answer, $offset, $Count - $offset)
        $remaining = $Timeout - [int]$Timer.ElapsedMilliseconds
        if ($remaining -le 0 -or !$read.Wait($remaining)) { throw 'GPU response timed out' }
        if ($read.Result -le 0) { throw 'GPU worker exited before completing its reply' }
        $offset += $read.Result
    }
    return ,$answer
}

function Invoke-Worker($Process, [hashtable]$Request, [int]$Timeout) {
    $raw = [Text.Encoding]::UTF8.GetBytes(($Request | ConvertTo-Json -Depth 4 -Compress))
    $length = [BitConverter]::GetBytes([uint32]$raw.Length)
    if ([BitConverter]::IsLittleEndian) { [array]::Reverse($length) }
    $inputStream = $Process.StandardInput.BaseStream
    $inputStream.Write($length, 0, $length.Length)
    $inputStream.Write($raw, 0, $raw.Length)
    $inputStream.Flush()
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $output = $Process.StandardOutput.BaseStream
    $prefix = Read-Bytes $output 4 $timer $Timeout
    if ([BitConverter]::IsLittleEndian) { [array]::Reverse($prefix) }
    $size = [BitConverter]::ToUInt32($prefix, 0)
    if ($size -eq 0 -or $size -gt 65536) { throw 'Invalid GPU worker reply size' }
    $payload = Read-Bytes $output $size $timer $Timeout
    ConvertFrom-Json -NoEnumerate ([Text.Encoding]::UTF8.GetString($payload))
}

function Close-Worker($Process) {
    $Process.StandardInput.Close()
    if (!$Process.WaitForExit(1500)) {
        $Process.Kill()
        if (!$Process.WaitForExit(5000)) { throw 'GPU worker did not terminate' }
    }
    $Process.Dispose()
}

$list = Start-Worker
try { $adapters = Invoke-Worker $list @{ list = $true } 25000 }
finally { Close-Worker $list }
if ($adapters.Count -eq 0) { throw 'No physical compute adapter is available' }

$results = foreach ($adapter in $adapters) {
    $worker = Start-Worker
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $failure = $null
    $hashes = 0
    try {
        if ((Invoke-Worker $worker @{ open = $adapter } 25000) -ne $true) { throw 'Adapter failed its startup vector' }
        $header = [byte[]]::new(122)
        $header[1] = 1
        $header[5] = 8
        [array]::Fill[byte]($header, 255, 82, 40)
        $boundary = [Convert]::ToHexString($header).ToLowerInvariant()
        if ((Invoke-Worker $worker @{ header = $boundary; count = 1 } 10000) -ne 0) {
            throw 'Wrong offset at the maximum nonce'
        }
        for ($index = 0; $index -lt 32; $index++) {
            [array]::Clear($header, 82, 40)
            $header[113] = 1
            $header[117] = [byte]$index
            $strict = [Convert]::ToHexString($header).ToLowerInvariant()
            if ((Invoke-Worker $worker @{ header = $strict; count = 16384 } 10000) -ne [uint32]::MaxValue) {
                throw 'Unexpected solution for the strict target'
            }
            $hashes += 16384
        }
    } catch {
        $failure = $_.Exception.Message
    } finally {
        Close-Worker $worker
    }
    [ordered]@{ device=$adapter[3]; backend=$adapter[4]; startupAndScanPassed=($null -eq $failure);
        hashes=$hashes; elapsedMs=$timer.ElapsedMilliseconds; failure=$failure }
}
ConvertTo-Json -Depth 4 -InputObject @($results)
