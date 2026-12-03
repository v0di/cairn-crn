param(
    [Parameter(Mandatory)][string]$OldExe,
    [Parameter(Mandatory)][string]$NewExe,
    [Parameter(Mandatory)][string]$Evidence
)

$ErrorActionPreference = 'Stop'
$old = (Resolve-Path -LiteralPath $OldExe).ProviderPath
$new = (Resolve-Path -LiteralPath $NewExe).ProviderPath
$scratch = Join-Path ([IO.Path]::GetTempPath()) ('cairn-37m-reset-' + [Guid]::NewGuid().ToString('N'))
New-Item -ItemType Directory -Path $scratch | Out-Null

function Confirm-Command([string]$Exe, [string[]]$Command) {
    $result = @(& $Exe @Command 2>&1)
    if ($LASTEXITCODE) { throw "Cairn command $($Command[0]) $($Command[1]) failed." }
    $result -join "`n" | ConvertFrom-Json
}
function Confirm-Rejected([string[]]$Command, [string]$Reason) {
    $result = @(& $new @Command 2>&1)
    if ($LASTEXITCODE -eq 0 -or ($result -join "`n") -notmatch [regex]::Escape($Reason)) {
        throw "Expected $Reason for $($Command[0]) $($Command[1])."
    }
}

function Start-ResetPeer([string]$Exe, [string]$Chain, [string]$Profile, [int]$Bootstrap = 0) {
    $info = [Diagnostics.ProcessStartInfo]::new($Exe)
    $info.CreateNoWindow = $true
    $info.UseShellExecute = $false
    $info.RedirectStandardOutput = $true
    $info.RedirectStandardError = $true
    $info.Environment['CAIRN_LOG_PEER_ERRORS'] = '1'
    $flags = @('node','start','--network',$Chain,'--dir',$Profile,'--bind','127.0.0.1',
        '--port','0','--rpc-port','0','--allow-local')
    if ($Bootstrap) { $flags += @('--connect-only','--peer',"127.0.0.1:$Bootstrap") }
    foreach ($flag in $flags) { $info.ArgumentList.Add($flag) }
    $process = [Diagnostics.Process]::Start($info)
    try {
        $trace = $process.StandardError.ReadToEndAsync()
        $line = $process.StandardOutput.ReadLineAsync()
        if (!$line.Wait(15000) -or !$line.Result) { throw 'Isolated peer did not start.' }
        $ready = $line.Result | ConvertFrom-Json
        if (!$ready.ready -or !$ready.port) { throw 'Isolated peer reported invalid startup details.' }
        [pscustomobject]@{Process=$process;Trace=$trace;Port=$ready.port;Exe=$Exe;Profile=$Profile}
    } catch {
        if (!$process.HasExited) { $process.Kill() }
        $process.Dispose()
        throw
    }
}

function Confirm-OldPeerRejection([string]$Chain, [string]$Legacy, [string]$Current) {
    $previousPeer = $null
    $currentPeer = $null
    try {
        $previousPeer = Start-ResetPeer $old $Chain $Legacy
        $currentPeer = Start-ResetPeer $new $Chain $Current $previousPeer.Port
        Start-Sleep -Seconds 3
        foreach ($peer in @($currentPeer,$previousPeer)) {
            $status = Confirm-Command $peer.Exe @('node','status','--network',$Chain,'--dir',$peer.Profile)
            if ($status.connections -ne 0 -or $status.height -ne 0) { throw 'An older peer entered the replacement chain.' }
            $null = Confirm-Command $peer.Exe @('node','shutdown','--network',$Chain,'--dir',$peer.Profile)
            if (!$peer.Process.WaitForExit(12000) -or $peer.Process.ExitCode) { throw 'Isolated peer did not stop cleanly.' }
        }
        if (!$currentPeer.Trace.Wait(3000) -or $currentPeer.Trace.Result -notmatch 'handshake-network') {
            throw 'The new peer did not record the expected cross-version handshake rejection.'
        }
    } finally {
        foreach ($peer in @($currentPeer,$previousPeer) | Where-Object { $_ }) {
            if (!$peer.Process.HasExited) { $peer.Process.Kill(); $peer.Process.WaitForExit() }
            $peer.Process.Dispose()
        }
    }
}

$expected = [ordered]@{mainnet=6;testnet=7;regtest=8}
$report = foreach ($chain in $expected.Keys) {
    $previous = Join-Path $scratch "$chain-old"
    $profile = Join-Path $scratch "$chain-new"
    $blocks = Join-Path $scratch "$chain-archive"
    $wallet = Join-Path $scratch "$chain.wallet"
    $secret = [Guid]::NewGuid().ToString('N')
    $null = Confirm-Command $old @('node','init','--network',$chain,'--dir',$previous)
    $prior = Confirm-Command $old @('chain','export','--network',$chain,'--dir',$previous,'--out',$blocks)
    $null = $secret | & $old wallet create --network $chain --wallet $wallet --password-stdin
    if ($LASTEXITCODE) { throw 'Could not create the disposable legacy wallet.' }

    Confirm-Rejected @('node','init','--network',$chain,'--dir',$previous) 'database-network-format-or-policy'
    Confirm-Rejected @('wallet','address','--network',$chain,'--wallet',$wallet) 'wallet-format'
    Confirm-Rejected @('chain','import','--network',$chain,'--dir',$profile,'--file',$blocks) 'archive-genesis'
    $candidate = Confirm-Command $new @('node','init','--network',$chain,'--dir',$profile)
    $verified = Confirm-Command $new @('chain','verify','--network',$chain,'--dir',$profile)
    $recoverable = Confirm-Command $old @('chain','verify','--network',$chain,'--dir',$previous)
    $null = Confirm-Command $old @('wallet','address','--network',$chain,'--wallet',$wallet)
    $chainInfo = Confirm-Command $new @('genesis','show','--network',$chain)
    $networkId = [Convert]::ToUInt32($chainInfo.header.Substring(4,8),16)
    if ($candidate.height -ne 0 -or $candidate.tip -eq $prior.tip -or
        !$verified.verified -or !$recoverable.verified -or $networkId -ne $expected[$chain]) {
        throw "Reset or replay did not verify for $chain."
    }
    Confirm-OldPeerRejection $chain $previous $profile
    [pscustomobject]@{
        Network=$chain; NetworkId=$expected[$chain]; LegacyDatabaseRejected=$true
        LegacyWalletRejected=$true; LegacyArchiveRejected=$true
        ReplacementReplayed=$true; LegacyDataStillReadable=$true; LegacyPeerRejected=$true
    }
}
ConvertTo-Json -InputObject @($report) -Depth 3 | Set-Content -LiteralPath $Evidence -Encoding utf8NoBOM
$report
