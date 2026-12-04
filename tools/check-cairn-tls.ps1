param(
    [Parameter(Mandatory)][string]$OpenSsl,
    [Parameter(Mandatory)][string]$NetworkTest,
    [Parameter(Mandatory)][string]$RunDirectory
)

$ErrorActionPreference = 'Stop'
$OpenSsl = (Resolve-Path -LiteralPath $OpenSsl).Path
$NetworkTest = (Resolve-Path -LiteralPath $NetworkTest).Path
$run = (New-Item -Path $RunDirectory -ItemType Directory).FullName

function New-Process([string]$Executable, [string[]]$Arguments) {
    $info = [Diagnostics.ProcessStartInfo]::new($Executable)
    $info.WorkingDirectory = $run
    $info.UseShellExecute = $false
    $info.CreateNoWindow = $true
    $info.RedirectStandardInput = $true
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    foreach ($argument in $Arguments) { $info.ArgumentList.Add($argument) }
    $info
}

function Test-Handshake([string]$Endpoint, [string]$Group) {
    $info = New-Process $OpenSsl @('s_client','-connect',$Endpoint,'-tls1_3','-groups',$Group,
        '-ciphersuites','TLS_AES_256_GCM_SHA384','-alpn','cairn/1',
        '-sigalgs','ecdsa_secp256r1_sha256','-brief','-no_ticket')
    $client = [Diagnostics.Process]::Start($info)
    try {
        $client.StandardInput.Close()
        $out = $client.StandardOutput.ReadToEndAsync()
        $err = $client.StandardError.ReadToEndAsync()
        if (!$client.WaitForExit(12000)) { throw 'OpenSSL client timed out' }
        @{ exitCode=$client.ExitCode; details=$out.GetAwaiter().GetResult() + $err.GetAwaiter().GetResult() }
    } finally {
        if (!$client.HasExited) { $client.Kill(); $client.WaitForExit() }
        $client.Dispose()
    }
}

$database = Join-Path $run 'node.redb'
$start = New-Process $NetworkTest @('--exact','node_process_entry','--nocapture')
$start.Environment['CAIRN_TEST_NODE_DATABASE'] = $database
$start.Environment['CAIRN_TEST_WALLET_PIN'] = '0' * 128
$start.Environment['CAIRN_TEST_SYNC_PEER'] = ''
$server = [Diagnostics.Process]::Start($start)
try {
    $diagnostic = $server.StandardError.ReadToEndAsync()
    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    $endpoint = $null
    while (!$endpoint) {
        $pending = $server.StandardOutput.ReadLineAsync()
        $remaining = [int]($deadline - [DateTime]::UtcNow).TotalMilliseconds
        if ($remaining -le 0 -or !$pending.Wait($remaining) -or $null -eq $pending.Result) {
            throw 'Cairn test listener did not start'
        }
        if ($pending.Result -cmatch '^CAIRN_TEST_READY cairn:1:[0-9a-f]{8}\|(127\.0\.0\.1:[0-9]+)\|') {
            $endpoint = $Matches[1]
        }
    }
    $hybrid = Test-Handshake $endpoint 'SecP384r1MLKEM1024'
    if ($hybrid.details -notmatch 'Protocol version: TLSv1\.3' -or
        $hybrid.details -notmatch 'Ciphersuite: TLS_AES_256_GCM_SHA384' -or
        $hybrid.details -notmatch 'Negotiated TLS1\.3 group: SecP384r1MLKEM1024') {
        throw "Independent handshake did not negotiate the required profile: $($hybrid.details)"
    }
    $classical = Test-Handshake $endpoint 'P-384'
    if (!$classical.exitCode -or $classical.details -notmatch 'handshake failure') {
        throw "Classical-only client was not rejected: $($classical.details)"
    }
    $server.StandardInput.WriteLine('stop')
    $server.StandardInput.Close()
    if (!$server.WaitForExit(12000) -or $server.ExitCode) { throw 'Test listener failed to stop cleanly' }
    [ordered]@{
        provider = (& $OpenSsl version | Out-String).Trim()
        tls = 'TLSv1.3'
        group = 'SecP384r1MLKEM1024'
        cipher = 'TLS_AES_256_GCM_SHA384'
        classicalOnlyRejected = $true
        testScope = 'OpenSSL client to Cairn fixture listener, TLS only'
    } | ConvertTo-Json
} finally {
    if (!$server.HasExited) { $server.Kill(); $server.WaitForExit() }
    $server.Dispose()
    if (Test-Path -LiteralPath $database -PathType Leaf) { Remove-Item -LiteralPath $database }
}
