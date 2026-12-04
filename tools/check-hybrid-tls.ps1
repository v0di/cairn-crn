param([Parameter(Mandatory)][string]$OpenSsl, [Parameter(Mandatory)][string]$RunDirectory)
$ErrorActionPreference = 'Stop'
$OpenSsl = (Resolve-Path -LiteralPath $OpenSsl).Path
$run = (New-Item -Path $RunDirectory -ItemType Directory).FullName

function Start-CryptoProcess([string[]]$Arguments, [bool]$Redirect) {
    $start = [Diagnostics.ProcessStartInfo]::new($OpenSsl)
    $start.WorkingDirectory = $run
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardInput = $Redirect
    $start.RedirectStandardOutput = $Redirect
    $start.RedirectStandardError = $Redirect
    foreach ($argument in $Arguments) { $start.ArgumentList.Add($argument) }
    [Diagnostics.Process]::Start($start)
}

function Invoke-Client([string]$Endpoint, [string]$Group, [string]$Trust) {
    $arguments = @('s_client','-connect',$Endpoint,'-tls1_3','-groups',$Group,
        '-ciphersuites','TLS_AES_256_GCM_SHA384','-sigalgs','mldsa87','-brief',
        '-verify_return_error','-verify_ip','127.0.0.1','-CAfile',$Trust,
        '-cert','client.crt','-key','client.key','-no_ticket')
    $process = Start-CryptoProcess $arguments $true
    try {
        $process.StandardInput.Close()
        $out = $process.StandardOutput.ReadToEndAsync()
        $err = $process.StandardError.ReadToEndAsync()
        if (!$process.WaitForExit(12000)) { $process.Kill(); throw 'TLS smoke test timed out' }
        @{ code=$process.ExitCode; details=$out.GetAwaiter().GetResult() + $err.GetAwaiter().GetResult() }
    } finally { $process.Dispose() }
}

$server = $null
try {
    foreach ($role in 'server','client','alternate') {
        $arguments = @('req','-x509','-newkey','ML-DSA-87','-noenc','-days','1',
            '-subj',"/CN=Cairn disposable $role",'-addext','subjectAltName=IP:127.0.0.1',
            '-keyout',"$role.key",'-out',"$role.crt")
        $process = Start-CryptoProcess $arguments $false
        try { if (!$process.WaitForExit(12000)) { $process.Kill(); throw 'Test certificate timed out' }; if ($process.ExitCode) { throw 'Test certificate failed' } }
        finally { $process.Dispose() }
    }
    $reservation = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
    $reservation.Start()
    $endpoint = '127.0.0.1:' + $reservation.LocalEndpoint.Port
    $reservation.Stop()
    $hybrid = 'SecP384r1MLKEM1024'
    $server = Start-CryptoProcess @('s_server','-accept',$endpoint,'-tls1_3','-groups',$hybrid,
        '-ciphersuites','TLS_AES_256_GCM_SHA384','-sigalgs','mldsa87','-Verify','1','-verify_return_error',
        '-CAfile','client.crt','-cert','server.crt','-key','server.key','-quiet','-www','-no_ticket','-num_tickets','0') $true
    $serverOut = $server.StandardOutput.ReadToEndAsync()
    $serverErr = $server.StandardError.ReadToEndAsync()
    $accepted = $null
    for ($attempt = 0; $attempt -lt 20; ++$attempt) {
        $accepted = Invoke-Client $endpoint $hybrid 'server.crt'
        if ($accepted.details -notmatch 'connect:errno|Connection refused') { break }
        Start-Sleep -Milliseconds 100
    }
    if ($accepted.code -or $accepted.details -notmatch '(?i)SecP384r1MLKEM1024' -or
        $accepted.details -notmatch 'TLS_AES_256_GCM_SHA384' -or
        $accepted.details -notmatch '(?i)ML.?DSA.?87' -or $accepted.details -notmatch 'Verification: OK') {
        throw "Required TLS handshake failed: $($accepted.details)"
    }
    $classical = Invoke-Client $endpoint 'P-384' 'server.crt'
    if (!$classical.code -or $classical.details -notmatch 'handshake failure') { throw 'Classical-only negotiation was not rejected at handshake' }
    $wrong = Invoke-Client $endpoint $hybrid 'alternate.crt'
    if (!$wrong.code -or $wrong.details -notmatch 'certificate verify failed|self-signed certificate') { throw 'Wrong identity was not rejected' }
    $accepted.details.Trim()
    'Classical-only group rejected. Wrong server trust root rejected.'
} finally {
    if ($null -ne $server) {
        if (!$server.HasExited) { $server.Kill(); $server.WaitForExit() }
        $server.Dispose()
    }
    foreach ($role in 'server','client','alternate') {
        foreach ($ext in 'crt','key') {
            $path = Join-Path $run "$role.$ext"
            if (Test-Path -LiteralPath $path -PathType Leaf) { Remove-Item -LiteralPath $path }
        }
    }
}
