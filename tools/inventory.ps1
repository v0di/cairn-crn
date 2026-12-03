param(
    [string]$Cargo = 'cargo',
    [string]$Manifest = 'Cargo.toml',
    [string]$Target = '',
    [string]$Output = 'evidence/dependencies.json',
    [switch]$Audit,
    [switch]$RecordAdvisories
)
$ErrorActionPreference = 'Stop'
if ($RecordAdvisories -and !$Audit) { throw 'Recording advisories requires an OSV audit' }
$arguments = @('metadata','--manifest-path',$Manifest,'--locked','--offline','--format-version','1')
if ($Target) { $arguments += @('--filter-platform',$Target) }
$metadata = (& $Cargo @arguments | Out-String)
if ($LASTEXITCODE -ne 0) { throw 'Cargo metadata failed' }
$resolve = ConvertFrom-Json -InputObject $metadata
$registry = @($resolve.packages | Where-Object { $_.source } | Sort-Object name,version)
if ($registry.Count -eq 0 -or @($registry | Where-Object { -not $_.license }).Count -gt 0) {
    throw 'Registry dependency without a declared licence'
}
$lockfile = Join-Path ((Resolve-Path $Manifest).Path | Split-Path -Parent) 'Cargo.lock'
$packages = @($registry | Select-Object name,version,license)
$advisories = @()
if ($Audit) {
    for ($i = 0; $i -lt $packages.Count; $i += 100) {
        $length = [Math]::Min(100, $packages.Count - $i)
        $batch = $packages[$i..($i + $length - 1)]
        $queries = @($batch | ForEach-Object { @{
            package = @{ecosystem='crates.io';name=$_.name};version=$_.version
        }})
        $body = ConvertTo-Json -InputObject @{ queries = $queries } -Depth 5 -Compress
        $response = Invoke-RestMethod -Uri 'https://api.osv.dev/v1/querybatch' -TimeoutSec 30 -ContentType 'application/json' -Method Post -Body $body
        if ($null -eq $response.results -or $response.results.Count -ne $length) { throw 'Incomplete advisory response' }
        for ($j = 0; $j -lt $length; $j++) {
            $result = $response.results[$j]
            if ($null -eq $result -or $result.next_page_token) { throw 'Incomplete advisory result' }
            foreach ($issue in $result.vulns) {
                $advisories += [ordered]@{name=$batch[$j].name;version=$batch[$j].version;id=$issue.id}
            }
        }
    }
}
$record = [ordered]@{
    format = 1
    target = if ($Target) { $Target } else { 'all locked platforms' }
    lockSha256 = (Get-FileHash -Algorithm SHA256 -LiteralPath $lockfile).Hash.ToLowerInvariant()
    auditedAt = if ($Audit) { [DateTimeOffset]::UtcNow.ToString('o') } else { $null }
    advisoryDatabase = if ($Audit) { 'OSV' } else { $null }
    dependencies = $packages
    advisories = @($advisories)
}
$parent = Split-Path -Parent $Output
if ($parent) { New-Item -ItemType Directory -Force -Path $parent | Out-Null }
ConvertTo-Json -InputObject $record -Depth 8 | Set-Content -Encoding utf8 $Output
[ordered]@{packages=$packages.Count; advisoryMatches=$advisories.Count; output=$Output} |
    ConvertTo-Json -Compress
if ($advisories.Count -gt 0 -and !$RecordAdvisories) { throw 'Unresolved Rust advisory results are recorded in the inventory' }
