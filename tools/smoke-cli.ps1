param([Parameter(Mandatory)][string]$Executable, [Parameter(Mandatory)][string]$RunDirectory)

$ErrorActionPreference = 'Stop'
$Executable = (Resolve-Path -LiteralPath $Executable).Path
$run = (New-Item -ItemType Directory -Path $RunDirectory).FullName
$vectors = Join-Path $PSScriptRoot '../tests/vectors'
$addressOwner = [byte[]]::new(64)
$payload = [byte[]]([Text.Encoding]::ASCII.GetBytes('CAIRN/PQ/1') + @(11) +
    @(0,0,0,0,0,0,0,4,0x50,0x51,0,3) + @(0,0,0,0,0,0,0,64) + $addressOwner)
$checksum = [Convert]::ToHexString([Security.Cryptography.SHA3_512]::HashData($payload))[0..7] -join ''
$address = 'rcrn1' + ('0' * 128) + $checksum.ToLowerInvariant()

function Invoke-Cairn([string[]]$Arguments) {
    $result = & $Executable @Arguments | Out-String
    if ($LASTEXITCODE -ne 0) { throw "Cairn failed at $($Arguments[0])" }
    $result.Trim()
}

$archive = Join-Path $run 'regtest.redb'
$recovered = Join-Path $run 'recovered.redb'
$checks = [ordered]@{}
try {
    foreach ($profile in 'mainnet','testnet','regtest') {
        $fixture = if ($profile -eq 'regtest') { 'genesis.txt' } else { "genesis-$profile.txt" }
        $vector = Get-Content -LiteralPath (Join-Path $vectors $fixture)
        $actual = Invoke-Cairn @('--network',$profile,'genesis')
        if ($actual -notmatch [regex]::Escape("block=$($vector[4])") -or
            $actual -notmatch [regex]::Escape("proof=$($vector[3])")) { throw "Unexpected $profile genesis" }
        $checks[$profile] = $true
    }
    $null = Invoke-Cairn @('init',$archive)
    $mined = Invoke-Cairn @('mine',$archive,$address)
    if ($mined -notmatch '^height=1 block=[0-9a-f]{128}$') { throw 'Unexpected mining result' }
    $balance = Invoke-Cairn @('balance',$archive,$address)
    if ($balance -cne 'spendable_grains=0 immature_grains=5000000000') { throw 'Unexpected immature reward' }
    $before = Invoke-Cairn @('verify',$archive)
    $null = Invoke-Cairn @('recover-db',$archive,$recovered)
    $after = Invoke-Cairn @('verify',$recovered)
    if ($before -cne $after -or $after -notmatch '^height=1 ') { throw 'Recovery and replay diverged' }
    [ordered]@{
        sha256 = (Get-FileHash -LiteralPath $Executable).Hash.ToLowerInvariant()
        genesis = $checks
        minedHeight = 1
        immatureGrains = 5000000000
        independentReplayAndRecoveryAgree = $true
    } | ConvertTo-Json
} finally {
    foreach ($name in $archive,$recovered) {
        if (Test-Path -LiteralPath $name -PathType Leaf) { Remove-Item -LiteralPath $name }
    }
}
