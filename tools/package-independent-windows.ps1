param(
    [Parameter(Mandatory)]
    [string]$Destination
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$output = [IO.Path]::GetFullPath($Destination, $root)
if (Test-Path -LiteralPath $output) { throw 'Choose a new output directory.' }

$compiler = (& rustc -vV | Out-String).Trim()
if ($LASTEXITCODE -ne 0 -or $compiler -notmatch '^rustc 1\.100\.0 ' -or
    $compiler -notmatch 'host: x86_64-pc-windows-gnu') {
    throw 'Use Rust 1.100.0 for x86_64-pc-windows-gnu.'
}

$products = 'cairn-node','cairn-wallet','cairn-miner'
$stage = Join-Path (Split-Path -Parent $output) ('cairn-package-' + [Guid]::NewGuid().ToString('n').Substring(0,8))
$incoming = Join-Path $stage 'packages'
New-Item -ItemType Directory -Path $incoming -Force | Out-Null

$saved = @{}
foreach ($name in 'CARGO_TARGET_DIR','CARGO_ENCODED_RUSTFLAGS','CARGO_INCREMENTAL','SOURCE_DATE_EPOCH') {
    $saved[$name] = [Environment]::GetEnvironmentVariable($name)
}

$manifests = @('Cargo.toml','Cargo.lock','rust-toolchain.toml','src')
$sums = @{}
$buildFlags = @()
if ($saved.CARGO_ENCODED_RUSTFLAGS) { $buildFlags += $saved.CARGO_ENCODED_RUSTFLAGS.Split([char]31) }
$buildFlags += @('-C','strip=symbols','-C','link-arg=-Wl,--no-insert-timestamp')

Push-Location $root
try {
    $metadata = & cargo metadata --locked --offline --filter-platform x86_64-pc-windows-gnu --format-version 1
    if ($LASTEXITCODE -ne 0) { throw 'Cannot load locked dependency metadata.' }
    $graph = $metadata | ConvertFrom-Json
    $dependencies = @($graph.packages | Where-Object source)
    $registryRoots = @($dependencies | ForEach-Object {
        Split-Path -Parent (Split-Path -Parent $_.manifest_path)
    } | Sort-Object -Unique)
    $inventory = @($dependencies | Sort-Object name,version | Select-Object name,version,license)
    $sysroot = (& rustc --print sysroot | Out-String).Trim()
    if ($LASTEXITCODE -ne 0) { throw 'Cannot locate the Rust toolchain licences.' }
    foreach ($build in 'a','b') {
        $source = Join-Path $stage $build
        New-Item -ItemType Directory $source | Out-Null
        foreach ($entry in $manifests) { Copy-Item -LiteralPath $entry -Destination $source -Recurse }
        $flags = @($buildFlags)
        foreach ($directory in @($source) + $registryRoots) {
            $mapped = if ($directory -ceq $source) { '/cairn' } else { '/registry' }
            foreach ($form in @($directory,$directory.Replace('\','/')) | Select-Object -Unique) {
                $flags += "--remap-path-prefix=$form=$mapped"
            }
        }
        $env:CARGO_INCREMENTAL = '0'
        $env:SOURCE_DATE_EPOCH = '1794614400'
        $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
        $env:CARGO_TARGET_DIR = Join-Path $source 'obj'
        $arguments = @('build','--release','--locked','--offline','--manifest-path',(Join-Path $source 'Cargo.toml'))
        foreach ($product in $products) { $arguments += @('--bin',$product) }
        & cargo @arguments
        if ($LASTEXITCODE -ne 0) { throw "Clean build $build failed." }
        foreach ($product in $products) {
            $file = Join-Path $env:CARGO_TARGET_DIR "release/$product.exe"
            $hash = (Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash.ToLowerInvariant()
            if ($build -eq 'a') {
                $sums[$product] = $hash
            } elseif ($sums[$product] -cne $hash) {
                throw "Clean builds differ for $product. First SHA-256 $($sums[$product]), second $hash."
            }
        }
    }

    foreach ($product in $products) {
        $package = Join-Path $stage "$product-windows-x64"
        $notices = Join-Path $package 'third-party'
        New-Item -ItemType Directory -Path $notices -Force | Out-Null
        Copy-Item -LiteralPath "LICENSE","docs/INDEPENDENT_SERVICES.md",(Join-Path $stage "b/obj/release/$product.exe") -Destination $package
        foreach ($dependency in $dependencies) {
            $folder = Join-Path $notices "$($dependency.name)-$($dependency.version)"
            New-Item -ItemType Directory -Path $folder | Out-Null
            Get-ChildItem -LiteralPath (Split-Path -Parent $dependency.manifest_path) -File |
                Where-Object { $_.Name -match '^(license|copying|notice|unlicense)([._-]|$)' } |
                Copy-Item -Destination $folder
        }
        $rustDocs = Join-Path $sysroot 'share/doc/rust'
        $rustNotices = (Join-Path $rustDocs 'licenses'),(Join-Path $rustDocs 'COPYRIGHT-library.html')
        Copy-Item -LiteralPath $rustNotices -Destination $notices -Recurse
        & (Join-Path $package "$product.exe") --help
        if ($LASTEXITCODE -ne 0) { throw "Smoke test failed for $product." }
        & ./tools/privacy.ps1 -Path $package
        Compress-Archive -LiteralPath $package -DestinationPath (Join-Path $incoming "$product-windows-x64.zip")
    }

    Get-ChildItem -LiteralPath $incoming -Filter '*.zip' -File | Sort-Object Name | ForEach-Object {
        "$((Get-FileHash -LiteralPath $_.FullName -Algorithm SHA256).Hash.ToLowerInvariant())  $($_.Name)"
    } | Set-Content -Encoding utf8NoBOM (Join-Path $incoming 'SHA256SUMS')
    $sums | ConvertTo-Json | Set-Content -Encoding utf8NoBOM (Join-Path $incoming 'REPRODUCIBLE_BINARIES.json')
    Move-Item -LiteralPath $incoming -Destination $output
} finally {
    Pop-Location
    foreach ($variable in $saved.Keys) {
        [Environment]::SetEnvironmentVariable($variable,$saved[$variable])
    }
}
