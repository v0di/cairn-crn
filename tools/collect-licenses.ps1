param(
    [Parameter(Mandatory)][string]$Registry,
    [Parameter(Mandatory)][string[]]$Inventories,
    [Parameter(Mandatory)][string]$Destination
)

$ErrorActionPreference = 'Stop'
$registryRoot = (Resolve-Path -LiteralPath $Registry).Path
$packages = foreach ($inventory in $Inventories) {
    $record = Get-Content -LiteralPath $inventory -Raw | ConvertFrom-Json
    $record.dependencies
}
$packages = @($packages | Sort-Object name, version -Unique)
if (!$packages.Count) { throw 'No resolved Cargo packages' }
$notes = [Collections.Generic.List[string]]::new()
$texts = [ordered]@{}
$missing = [Collections.Generic.List[string]]::new()
foreach ($package in $packages) {
    if ($package.name -cnotmatch '^[a-zA-Z0-9_-]+$' -or $package.version -cnotmatch '^[0-9][a-zA-Z0-9.+-]*$' -or !$package.license) {
        throw 'Invalid Cargo inventory entry'
    }
    $id = "$($package.name)-$($package.version)"
    $source = Join-Path $registryRoot $id
    $files = @(Get-ChildItem -LiteralPath $source -File | Where-Object { $_.Name -match '^(license|licence|copying|notice|unlicense)([._-]|$)' })
    $notes.Add("$id ($($package.license)) https://crates.io/crates/$($package.name)/$($package.version)")
    foreach ($file in $files) {
        $digest = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        if (!$texts.Contains($digest)) { $texts[$digest] = Get-Content -LiteralPath $file.FullName -Raw }
        $notes.Add("  $($file.Name) $digest")
    }
    if (!$files.Count) { $missing.Add($id) }
}
$output = [Collections.Generic.List[string]]::new()
$output.Add('Cairn Rust dependency notices')
$output.Add('')
$output.AddRange($notes)
foreach ($digest in $texts.Keys) {
    $output.Add('')
    $output.Add("----- $digest -----")
    $output.Add($texts[$digest].TrimEnd())
}
Set-Content -LiteralPath $Destination -Value $output -Encoding utf8NoBOM
[ordered]@{packages=$packages.Count; uniqueTexts=$texts.Count; declarationsOnly=$missing.ToArray()} | ConvertTo-Json
