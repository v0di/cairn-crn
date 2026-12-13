param(
    [string]$Cargo = 'cargo',
    [string]$Rustc = 'rustc',
    [string]$Destination = 'dist/cairn-windows-x64',
    [string]$Inventory = 'evidence/core-dependencies.json',
    [string]$Reproducibility = 'evidence/core-reproducibility.json'
)
$ErrorActionPreference = 'Stop'
$source = (Get-Location).Path
$compiler = (& $Rustc -vV | Out-String).Trim()
if ($LASTEXITCODE -ne 0 -or $compiler -notmatch '^rustc 1\.100\.0 ' -or $compiler -notmatch 'host: x86_64-pc-windows-gnu') {
    throw 'Use pinned Rust 1.100.0 with the Windows GNU host'
}
$destinationPath = [IO.Path]::GetFullPath($Destination,$source)
if (Test-Path -LiteralPath $destinationPath) { throw 'Choose a new release folder' }
$inventoryData = Get-Content -LiteralPath $Inventory -Raw | ConvertFrom-Json
$locked = (Get-FileHash -LiteralPath Cargo.lock -Algorithm SHA256).Hash.ToLowerInvariant()
if (!$inventoryData.auditedAt -or $inventoryData.lockSha256 -cne $locked -or $inventoryData.advisories.Count) {
    throw 'Dependency inventory must match the current lock and pass its advisory check'
}
$root = [IO.Path]::Combine($source, 'var', ('r-' + [Guid]::NewGuid().ToString('N').Substring(0,10)))
New-Item -ItemType Directory -Path $root | Out-Null
$baseFlags = [Environment]::GetEnvironmentVariable('CARGO_ENCODED_RUSTFLAGS')
$baseTarget = [Environment]::GetEnvironmentVariable('CARGO_TARGET_DIR')
$baseEpoch = [Environment]::GetEnvironmentVariable('SOURCE_DATE_EPOCH')
$baseIncremental = [Environment]::GetEnvironmentVariable('CARGO_INCREMENTAL')
$sourceEntries = @(
    'src','tests','examples','.github','tools','Cargo.toml','Cargo.lock','rust-toolchain.toml','.gitignore',
    'LICENSE','README.md','PROTOCOL.md','PLAN.md','STATUS.md','SECURITY.md','SPEC.md','THREAT_MODEL.md',
    'STORAGE.md','WIRE.md','DECISIONS.md','VALIDATION_REPORT.md','REVIEW.md'
)
$meta = (& $Cargo metadata --locked --offline --format-version 1 --filter-platform x86_64-pc-windows-gnu | Out-String) | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw 'Cannot read locked core dependencies' }
$crates = @($meta.packages | Where-Object { $_.source })
$registry = Split-Path -Parent (Split-Path -Parent $crates[0].manifest_path)

function Build-Clean([string]$Name) {
    $folder = Join-Path $root $Name
    New-Item -ItemType Directory -Path $folder | Out-Null
    foreach ($item in $sourceEntries) { Copy-Item -LiteralPath (Join-Path $source $item) -Destination $folder -Recurse }
    $flags = @()
    if ($baseFlags) { $flags += $baseFlags.Split([char]31) }
    $flags += @('-C','strip=symbols','-C','link-arg=-Wl,--no-insert-timestamp')
    foreach ($identity in @(@($folder,'/cairn'),@($registry,'/registry'))) {
        foreach ($form in @($identity[0],$identity[0].Replace('\','/')) | Select-Object -Unique) {
            $flags += "--remap-path-prefix=$form=$($identity[1])"
        }
    }
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    $env:CARGO_TARGET_DIR = Join-Path $folder 'obj'
    $env:SOURCE_DATE_EPOCH = '1794614400'
    $env:CARGO_INCREMENTAL = '0'
    Push-Location $folder
    try {
        & $Cargo build --release --locked --offline --bin cairn | Out-Host
        if ($LASTEXITCODE -ne 0) { throw "Clean build $Name failed" }
    } finally { Pop-Location }
    Join-Path $folder 'obj/release/cairn.exe'
}

try {
    $first = Build-Clean 'a'
    $second = Build-Clean 'b'
} finally {
    [Environment]::SetEnvironmentVariable('CARGO_ENCODED_RUSTFLAGS',$baseFlags)
    [Environment]::SetEnvironmentVariable('CARGO_TARGET_DIR',$baseTarget)
    [Environment]::SetEnvironmentVariable('SOURCE_DATE_EPOCH',$baseEpoch)
    [Environment]::SetEnvironmentVariable('CARGO_INCREMENTAL',$baseIncremental)
}
$hashA = (Get-FileHash -LiteralPath $first -Algorithm SHA256).Hash.ToLowerInvariant()
$hashB = (Get-FileHash -LiteralPath $second -Algorithm SHA256).Hash.ToLowerInvariant()
New-Item -ItemType Directory -Force evidence | Out-Null
[ordered]@{compiler=$compiler;reproducible=($hashA -ceq $hashB);first=$hashA;second=$hashB;bytes=(Get-Item $first).Length} |
    ConvertTo-Json | Set-Content -Encoding utf8 -LiteralPath $Reproducibility
if ($hashA -cne $hashB) { throw 'Clean executables differ; see the reproducibility record' }
New-Item -ItemType Directory $destinationPath | Out-Null
Copy-Item -LiteralPath $first,$(Join-Path $source 'LICENSE') -Destination $destinationPath
Copy-Item -LiteralPath $Inventory -Destination (Join-Path $destinationPath 'CORE-SBOM.json')
$notices = Join-Path $destinationPath 'third-party'
New-Item -ItemType Directory $notices | Out-Null
foreach ($crate in $crates) {
    $folder = Join-Path $notices ($crate.name + '-' + $crate.version)
    New-Item -ItemType Directory $folder | Out-Null
    Get-ChildItem -LiteralPath (Split-Path -Parent $crate.manifest_path) -File |
        Where-Object { $_.Name -match '^(license|copying|notice|unlicense)([._-]|$)' } |
        Copy-Item -Destination $folder
    @($crate.license, ("https://crates.io/crates/" + $crate.name)) |
        Set-Content -Encoding utf8 (Join-Path $folder 'licence-source.txt')
}
$sysroot = (& $Rustc --print sysroot | Out-String).Trim()
$rustNotices = Join-Path $sysroot 'share/doc/rust'
Copy-Item -LiteralPath (Join-Path $rustNotices 'licenses'),(Join-Path $rustNotices 'COPYRIGHT-library.html') -Destination $notices -Recurse
& (Join-Path $source 'tools/privacy.ps1') -Path $destinationPath | Out-Host
$files = @(Get-ChildItem -LiteralPath $destinationPath -File -Recurse | Sort-Object FullName)
$checksums = @($files | ForEach-Object {
    $relative = [IO.Path]::GetRelativePath($destinationPath,$_.FullName).Replace('\','/')
    $hash = (Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    "$hash  $relative"
})
$checksums | Set-Content -Encoding utf8NoBOM (Join-Path $destinationPath 'SHA256SUMS')
[ordered]@{directory=$Destination;payloadFiles=$files.Count;coreSha256=$hashA} |
    ConvertTo-Json
