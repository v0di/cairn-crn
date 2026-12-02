param(
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$Evidence
)

$ErrorActionPreference = 'Stop'
$node = (Resolve-Path -LiteralPath $Exe).ProviderPath
$output = [IO.Path]::GetFullPath($Evidence)
$temp = Join-Path ([IO.Path]::GetTempPath()) ('cairn-address-smoke-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $temp | Out-Null

function Start-TestNode([string]$Network, [string]$Profile, [int]$Port, [string]$ReadyFile) {
    $arguments = @(
        'node','start','--network',$Network,'--dir',('"' + $Profile + '"'),
        '--port','0','--rpc-port','0','--wallet-bind',"127.0.0.1:$Port",'--wallet-advertise',"localhost:$Port"
    )
    Start-Process -FilePath $node -ArgumentList $arguments -WindowStyle Hidden -PassThru `
        -RedirectStandardOutput $ReadyFile -RedirectStandardError ($ReadyFile + '.error')
}

function Read-Node([Diagnostics.Process]$Process, [string]$Network, [string]$Profile, [string]$ReadyFile) {
    $deadline = [DateTime]::UtcNow.AddSeconds(30)
    do {
        $Process.Refresh()
        if ($Process.HasExited) { throw "Isolated $Network process exited at startup." }
        $line = Get-Content -LiteralPath $ReadyFile -TotalCount 1
        if ($line) {
            $ready = $line | ConvertFrom-Json
            if (!$ready.ready -or $ready.network -ne $Network) { throw "Unexpected $Network startup result." }
            $info = & $node wallet-endpoint info --network $Network --dir $Profile | ConvertFrom-Json
            if ($LASTEXITCODE -or $info.network -ne $Network -or $info.address -ne "localhost:$($ready.walletPort)" -or
                $info.fingerprint -cnotmatch '^[0-9a-f]{64}$') { throw "Wallet connection details failed validation on $Network." }
            $legacy = & $node phone info --network $Network --dir $Profile | ConvertFrom-Json
            if ($LASTEXITCODE -or $legacy.address -cne $info.address -or
                $legacy.fingerprint -cne $info.fingerprint -or $legacy.network -ne $info.network) {
                throw "The legacy command produced different connection details on $Network."
            }
            return [pscustomobject]@{Port=$ready.walletPort;Fingerprint=$info.fingerprint;Address=$info.address}
        }
        Start-Sleep -Milliseconds 150
    } while ([DateTime]::UtcNow -lt $deadline)
    throw "Isolated $Network node timed out at startup."
}

function Stop-TestNode([Diagnostics.Process]$Process, [string]$Network, [string]$Profile) {
    $Process.Refresh()
    if ($Process.HasExited) { return }
    $stopped = & $node node shutdown --network $Network --dir $Profile | ConvertFrom-Json
    if ($LASTEXITCODE -or !$stopped.stopped -or !$Process.WaitForExit(15000)) {
        throw "Isolated $Network shutdown failed."
    }
}

$results = foreach ($network in @('regtest','testnet','mainnet')) {
    $profile = Join-Path $temp $network
    $first = Join-Path $temp "$network-first.log"
    $second = Join-Path $temp "$network-restart.log"
    $process = Start-TestNode $network $profile 0 $first
    try { $before = Read-Node $process $network $profile $first }
    finally { Stop-TestNode $process $network $profile }
    $process = Start-TestNode $network $profile $before.Port $second
    try { $after = Read-Node $process $network $profile $second }
    finally { Stop-TestNode $process $network $profile }
    if ($before.Port -ne $after.Port -or $before.Fingerprint -cne $after.Fingerprint) {
        throw "Isolated $network wallet identity changed across restart."
    }
    [pscustomobject]@{Network=$network;WalletPortReused=$true;CertificateFingerprintPreserved=$true}
}
$results | ConvertTo-Json | Set-Content -LiteralPath $output -Encoding utf8NoBOM
$results
