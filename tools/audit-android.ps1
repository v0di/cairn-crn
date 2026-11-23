param(
    [switch]$Offline,
    [switch]$WalletUi,
    [string]$Evidence = 'evidence/m35-android-maven.json'
)
$ErrorActionPreference = 'Stop'
if (!$env:JAVA_HOME -or !$env:ANDROID_HOME) { throw 'Set JAVA_HOME and ANDROID_HOME' }
$repo = Split-Path -Parent $PSScriptRoot
$target = Join-Path $repo $Evidence
$options = @('--no-daemon','--max-workers=2')
$project = Join-Path $repo 'mobile/android'
if ($WalletUi) {
    $project = Join-Path $repo 'wallet-ui/android'
    $options += @('-I',(Join-Path $PSScriptRoot 'wallet-ui-android-inventory.gradle'),'walletDependencyAudit')
} else {
    $options += ':app:cairnInventory'
}
if ($Offline) { $options += '--offline' }
Push-Location $project
try {
    $inventory = & .\gradlew.bat @options 2>&1
    if ($LASTEXITCODE -ne 0) { $inventory | Out-Host; throw 'Gradle dependency resolution failed' }
} finally { Pop-Location }
$rows = @($inventory | ForEach-Object {
    if ($_ -match '^CAIRN_DEP\|(runtime|instrumentation|test|build)\|([A-Za-z0-9_.-]+:[A-Za-z0-9_.-]+)\|([A-Za-z0-9+_.-]+)$') {
        [pscustomobject]@{scope=$Matches[1];name=$Matches[2];version=$Matches[3]}
    }
} | Sort-Object scope,name,version -Unique)
if (@($rows.scope | Sort-Object -Unique).Count -ne 3) { throw 'Missing a dependency scope' }
$queries = @($rows | Sort-Object name,version -Unique)
$advisories = @()
for ($begin = 0; $begin -lt $queries.Count; $begin += 100) {
    $end = [Math]::Min($begin + 99,$queries.Count-1)
    $batch = @($queries[$begin..$end])
    $body = ConvertTo-Json -Compress -Depth 5 @{queries=@($batch | ForEach-Object {
        @{package=@{ecosystem='Maven';name=$_.name};version=$_.version}
    })}
    $reply = Invoke-RestMethod -Uri 'https://api.osv.dev/v1/querybatch' -TimeoutSec 45 -Method Post -ContentType 'application/json' -Body $body
    if ($null -eq $reply.results -or $reply.results.Count -ne $batch.Count) { throw 'Incomplete Maven advisory batch' }
    for ($i = 0; $i -lt $batch.Count; $i++) {
        $result = $reply.results[$i]
        if ($null -eq $result -or $result.next_page_token) { throw 'Incomplete Maven advisory result' }
        $package = $batch[$i]
        foreach ($issue in $result.vulns) {
            $scopes = @($rows | Where-Object { $_.name -eq $package.name -and $_.version -eq $package.version } |
                Select-Object -ExpandProperty scope)
            $advisories += [pscustomobject]@{ name=$package.name; version=$package.version; id=$issue.id; scopes=$scopes }
        }
    }
}
[ordered]@{checkedAt=[DateTimeOffset]::UtcNow.ToString('o');database='OSV';dependencies=$rows;advisories=$advisories} |
    ConvertTo-Json -Depth 7 | Set-Content -Encoding utf8 -LiteralPath $target
$runtime = @($advisories | Where-Object { $_.scopes -contains 'runtime' })
[ordered]@{coordinates=$queries.Count;scopeOccurrences=$rows.Count;advisories=$advisories.Count;runtime=$runtime.Count} |
    ConvertTo-Json
if ($runtime.Count) { throw 'Maven runtime advisories require review' }
