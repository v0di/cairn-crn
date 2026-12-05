param(
    [Parameter(Mandatory)][string]$Packages,
    [Parameter(Mandatory)][string]$RunDirectory
)

$ErrorActionPreference = 'Stop'
$source = (Resolve-Path -LiteralPath $Packages).Path
if (Test-Path -LiteralPath $RunDirectory) { throw 'Use a new smoke-test directory.' }
$run = (New-Item -ItemType Directory -Path $RunDirectory).FullName
$manifest = Get-Content -LiteralPath (Join-Path $source 'SHA256SUMS')
$binaryHashes = Get-Content -LiteralPath (Join-Path $source 'REPRODUCIBLE_BINARIES.json') -Raw | ConvertFrom-Json
foreach ($product in 'cairn-node','cairn-wallet','cairn-miner') {
    $zip = "$product-windows-x64.zip"
    $artifact = Join-Path $source $zip
    $actual = (Get-FileHash -LiteralPath $artifact -Algorithm SHA256).Hash.ToLowerInvariant()
    if ("$actual  $zip" -cnotin $manifest) { throw "Archive checksum mismatch for $product." }
    Expand-Archive -LiteralPath $artifact -DestinationPath $run
    $binary = Join-Path $run "$product-windows-x64/$product.exe"
    if ((Get-FileHash -LiteralPath $binary -Algorithm SHA256).Hash.ToLowerInvariant() -cne $binaryHashes.$product) {
        throw "Executable checksum mismatch for $product."
    }
    $help = & $binary --help
    if ($LASTEXITCODE -ne 0 -or !$help) { throw "Help failed for $product." }
}

$node = Join-Path $run 'cairn-node-windows-x64/cairn-node.exe'
$genesis = [ordered]@{}
foreach ($network in 'regtest','testnet','mainnet') {
    $database = Join-Path $run "$network.redb"
    $created = & $node --network $network init $database
    if ($LASTEXITCODE -ne 0 -or $created -notmatch '^genesis=[0-9a-f]{128}$') {
        throw "Genesis creation failed for $network."
    }
    $verified = & $node --network $network verify $database
    if ($LASTEXITCODE -ne 0 -or $verified -cne $created.Replace('genesis=','height=0 tip=')) {
        throw "Genesis verification failed for $network."
    }
    $genesis[$network] = $created.Substring(8)
}
if (@($genesis.Values | Sort-Object -Unique).Count -ne 3) { throw 'Genesis identifiers collided.' }
$regtest = Join-Path $run 'regtest.redb'
$before = (Get-FileHash -LiteralPath $regtest -Algorithm SHA256).Hash
& $node --network mainnet verify $regtest 2>$null
if ($LASTEXITCODE -eq 0 -or $before -cne (Get-FileHash -LiteralPath $regtest -Algorithm SHA256).Hash) {
    throw 'Wrong-network verification failed to preserve the archive.'
}
$recovered = Join-Path $run 'recovered.redb'
$replayed = & $node --network regtest recover $regtest $recovered
if ($LASTEXITCODE -ne 0 -or $replayed -cne "tip=$($genesis.regtest)") { throw 'Recovery failed.' }
$verified = & $node --network regtest verify $recovered
if ($LASTEXITCODE -ne 0 -or $verified -cne "height=0 tip=$($genesis.regtest)") { throw 'Recovered archive did not verify.' }

[ordered]@{
    verifiedPackages = 3
    verifiedNetworks = @($genesis.Keys)
    wrongNetworkPreservedDatabase = $true
    recoveryReplayAgreed = $true
} | ConvertTo-Json
