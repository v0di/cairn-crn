param(
    [Parameter(Mandatory)][string]$BinDirectory,
    [Parameter(Mandatory)][string]$Inventory,
    [Parameter(Mandatory)][string]$ReadElf,
    [Parameter(Mandatory)][string]$Destination
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$platform = 'x86_64-unknown-linux-musl'
$output = [IO.Path]::GetFullPath($Destination,$root)
if (Test-Path -LiteralPath $output) { throw 'Choose a new output directory.' }
$proof = Get-Content -LiteralPath $Inventory -Raw | ConvertFrom-Json
$lock = (Get-FileHash -LiteralPath (Join-Path $root 'Cargo.lock') -Algorithm SHA256).Hash.ToLowerInvariant()
if ($proof.target -cne $platform -or $proof.lockSha256 -cne $lock -or !$proof.auditedAt -or
    $proof.advisoryDatabase -cne 'OSV' -or $proof.advisories.Count -ne 0) {
    throw 'A clean OSV inventory for the pinned Linux dependencies is required.'
}
$tools = (Resolve-Path -LiteralPath $BinDirectory).Path
$stage = Join-Path (Split-Path -Parent $output) ('cairn-linux-package-' + [Guid]::NewGuid().ToString('n').Substring(0,8))
$incoming = Join-Path $stage 'packages'
New-Item -ItemType Directory -Path $incoming -Force | Out-Null
$graph = & cargo metadata --manifest-path (Join-Path $root 'Cargo.toml') --locked --offline --format-version 1 --filter-platform $platform
if ($LASTEXITCODE -ne 0) { throw 'Cannot load locked Linux dependencies.' }
$packages = @((($graph | ConvertFrom-Json).packages) | Where-Object source)
$registry = @($packages | ForEach-Object { Split-Path -Parent (Split-Path -Parent $_.manifest_path) } | Sort-Object -Unique)
if ($registry.Count -ne 1) { throw 'Resolve the dependencies from one Cargo registry cache.' }
$notices = Join-Path $stage 'THIRD-PARTY-NOTICES.txt'
& (Join-Path $PSScriptRoot 'collect-licenses.ps1') -Registry $registry[0] -Inventories $Inventory -Destination $notices
$sysroot = (& rustc --print sysroot | Out-String).Trim()
if ($LASTEXITCODE -ne 0) { throw 'Cannot locate the Rust toolchain licences.' }
$rustDocs = Join-Path $sysroot 'share/doc/rust'

foreach ($product in 'cairn-node','cairn-wallet','cairn-miner') {
    $binary = Join-Path $tools $product
    $elf = (& $ReadElf -h -l -d $binary | Out-String)
    if ($LASTEXITCODE -ne 0 -or $elf -notmatch 'ELF64' -or $elf -notmatch '(?i)x86-64' -or
        $elf -match '\bINTERP\b|\bNEEDED\b') {
        throw "Expected a static x86-64 Linux executable for $product."
    }
    $folder = Join-Path $stage "$product-linux-x64"
    New-Item -ItemType Directory -Path $folder | Out-Null
    Copy-Item -LiteralPath $binary,$notices,(Join-Path $root 'LICENSE'),(Join-Path $root 'docs/INDEPENDENT_SERVICES.md') -Destination $folder
    Copy-Item -LiteralPath $Inventory -Destination (Join-Path $folder 'DEPENDENCIES.json')
    Copy-Item -LiteralPath (Join-Path $rustDocs 'licenses'),(Join-Path $rustDocs 'COPYRIGHT-library.html') -Destination $folder -Recurse
    & (Join-Path $PSScriptRoot 'privacy.ps1') -Path $folder

    $name = "$product-linux-x64.tar.gz"
    $stream = [IO.File]::Open((Join-Path $incoming $name),[IO.FileMode]::CreateNew)
    try {
        $gzip = [IO.Compression.GZipStream]::new($stream,[IO.Compression.CompressionLevel]::Optimal,$true)
        try {
            $tar = [System.Formats.Tar.TarWriter]::new($gzip,[System.Formats.Tar.TarEntryFormat]::Ustar,$true)
            try {
                foreach ($file in Get-ChildItem -LiteralPath $folder -File -Recurse | Sort-Object FullName) {
                    $relative = [IO.Path]::GetRelativePath($folder,$file.FullName).Replace('\','/')
                    $entry = [System.Formats.Tar.UstarTarEntry]::new([System.Formats.Tar.TarEntryType]::RegularFile,"$product-linux-x64/$relative")
                    $entry.ModificationTime = [DateTimeOffset]::FromUnixTimeSeconds(1794614400)
                    $entry.Mode = if ($relative -ceq $product) { [IO.UnixFileMode]493 } else { [IO.UnixFileMode]420 }
                    $payload = [IO.File]::OpenRead($file.FullName)
                    try { $entry.DataStream = $payload; $tar.WriteEntry($entry) } finally { $payload.Dispose() }
                }
            } finally { $tar.Dispose() }
        } finally { $gzip.Dispose() }
    } finally { $stream.Dispose() }
}

Get-ChildItem -LiteralPath $incoming -Filter '*.tar.gz' -File | Sort-Object Name | ForEach-Object {
    "$((Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant())  $($_.Name)"
} | Set-Content -LiteralPath (Join-Path $incoming 'SHA256SUMS') -Encoding utf8NoBOM
Move-Item -LiteralPath $incoming -Destination $output
