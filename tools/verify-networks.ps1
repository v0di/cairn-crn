param(
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$NetworkTest,
    [string]$RunDirectory = (Join-Path ([IO.Path]::GetTempPath()) ('cairn-networks-' + [Guid]::NewGuid().ToString('N')))
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $false
$binary = (Resolve-Path -LiteralPath $Exe).ProviderPath
$test = (Resolve-Path -LiteralPath $NetworkTest).ProviderPath
$root = (New-Item -ItemType Directory -Path $RunDirectory).FullName
$vectors = Join-Path $PSScriptRoot '../tests/vectors'
$networks = [ordered]@{ mainnet = 2048; testnet = 128; regtest = 2 }

$results = foreach ($network in $networks.Keys) {
    $fixture = if ($network -eq 'regtest') { 'genesis.txt' } else { "genesis-$network.txt" }
    $vector = Get-Content -LiteralPath (Join-Path $vectors $fixture)
    if ($vector.Count -ne 5 -or $vector[4] -cnotmatch '^[0-9a-f]{128}$') {
        throw "Invalid $network genesis fixture"
    }
    $id = $vector[4]
    $archive = Join-Path $root "$network.redb"
    $created = & $binary --network $network init $archive
    if ($LASTEXITCODE -or $created -cne "network=$network genesis=$id") {
        throw "$network did not initialize its expected archive"
    }
    $verified = & $binary --network $network verify $archive
    if ($LASTEXITCODE -or $verified -cne "height=0 tip=$id work=$($networks[$network])") {
        throw "$network genesis replay did not match the stated work"
    }
    $before = (Get-FileHash -LiteralPath $archive).Hash
    foreach ($alternate in ($networks.Keys | Where-Object { $_ -ne $network })) {
        $wrong = & $binary --network $alternate verify $archive 2>&1 | Out-String
        if (!$LASTEXITCODE -or $wrong -notmatch 'incompatible Cairn storage identity') {
            throw "$alternate did not explicitly reject the $network archive"
        }
        if ((Get-FileHash -LiteralPath $archive).Hash -cne $before) {
            throw "Foreign-network verification changed the $network archive"
        }
    }
    [ordered]@{ network = $network; genesis = $id; work = $networks[$network]; crossNetworkRejected = $true }
}
if (@($results.genesis | Select-Object -Unique).Count -ne 3) {
    throw 'Network genesis commitments collided'
}

$integration = & $test --test-threads=1 --skip node_process_entry 2>&1 | Out-String
$testExit = $LASTEXITCODE
$integration | Set-Content -LiteralPath (Join-Path $root 'network-integration.log')
if ($testExit -or $integration -notmatch '(?m)^test result: ok\. [1-9]\d* passed; 0 failed;') {
    throw 'Cairn loopback networking suite failed. See network-integration.log in the run directory.'
}

[ordered]@{
    executableSha256 = (Get-FileHash -LiteralPath $binary).Hash.ToLowerInvariant()
    networkTestSha256 = (Get-FileHash -LiteralPath $test).Hash.ToLowerInvariant()
    networks = @($results)
    loopbackIntegrationPassed = $true
} | ConvertTo-Json -Depth 4
