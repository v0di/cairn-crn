param(
    [string]$Cargo = 'cargo',
    [string]$Rustc = 'rustc',
    [string]$ReadElf = 'readelf',
    [string]$Inventory = 'evidence/m27-linux-dependencies.json',
    [string]$Destination = 'dist/cairn-linux-x64.tar.gz'
)

$ErrorActionPreference = 'Stop'
$target = 'x86_64-unknown-linux-musl'
$root = Split-Path -Parent $PSScriptRoot
$archivePath = [IO.Path]::GetFullPath($Destination,$root)
$inventoryPath = [IO.Path]::GetFullPath($Inventory,$root)
$sumPath = "$archivePath.sha256"
if ((Test-Path -LiteralPath $archivePath) -or (Test-Path -LiteralPath $sumPath)) {
    throw 'Choose a new Linux artifact path'
}
$compiler = (& $Rustc -vV | Out-String).Trim()
if ($LASTEXITCODE -ne 0 -or $compiler -notmatch '^rustc 1\.100\.0 ' -or $compiler -notmatch '(?m)^host: ([^\r\n]+)') {
    throw 'The pinned Rust toolchain is required'
}
$hostTarget = $Matches[1]
$sysroot = (& $Rustc --print sysroot | Out-String).Trim()
if ($LASTEXITCODE -ne 0) { throw 'Cannot locate the Rust sysroot' }
$lld = Join-Path $sysroot "lib/rustlib/$hostTarget/bin/rust-lld"
if ($IsWindows) { $lld += '.exe' }
if (!(Test-Path -LiteralPath $lld -PathType Leaf)) { throw 'Rust LLD is unavailable' }

$proof = Get-Content -LiteralPath $inventoryPath -Raw | ConvertFrom-Json
$lockHash = (Get-FileHash -LiteralPath (Join-Path $root 'Cargo.lock')).Hash.ToLowerInvariant()
if (!$proof.auditedAt -or $null -eq $proof.advisories -or $proof.advisoryDatabase -cne 'OSV' -or
    $proof.target -cne $target -or $proof.lockSha256 -cne $lockHash) {
    throw 'A Linux advisory inventory matching the current lockfile is required'
}
$applicable = @($proof.advisories | Where-Object {
    # The release flags below force the serial backend. RustSec lists that
    # backend as unaffected for this exact dependency and advisory.
    $_.id -cne 'RUSTSEC-2026-0620' -or $_.name -cne 'curve25519-dalek' -or $_.version -cne '4.1.3'
})
if ($applicable.Count) { throw 'The Linux inventory contains an applicable or unresolved advisory' }
if ($proof.advisories.Count) {
    Write-Host 'RUSTSEC-2026-0620 remains recorded. The Linux release explicitly selects the unaffected serial backend.'
}
$metadata = (& $Cargo metadata --manifest-path (Join-Path $root 'Cargo.toml') --locked --offline --format-version 1 --filter-platform $target | Out-String)
if ($LASTEXITCODE -ne 0) { throw 'Cannot resolve the Linux dependency graph' }
$graph = ConvertFrom-Json -InputObject $metadata
$selected = @($graph.packages | Where-Object source)
$registryRoots = @($selected | ForEach-Object { Split-Path -Parent (Split-Path -Parent $_.manifest_path) } | Sort-Object -Unique)
$scratch = Join-Path $root ('var/l-' + [Guid]::NewGuid().ToString('N').Substring(0,8))
$sourceEntries = @('src','Cargo.toml','Cargo.lock','rust-toolchain.toml')
$sourceSnapshot = Join-Path $scratch 'source'
New-Item -ItemType Directory -Path $sourceSnapshot -Force | Out-Null
foreach ($item in $sourceEntries) {
    Copy-Item -LiteralPath (Join-Path $root $item) -Destination $sourceSnapshot -Recurse
}
if ((Get-FileHash -LiteralPath (Join-Path $sourceSnapshot 'Cargo.lock')).Hash -ine $lockHash) {
    throw 'The source snapshot does not match the audited lockfile'
}
$saved = @{}
foreach ($variable in @('CARGO_ENCODED_RUSTFLAGS','CARGO_TARGET_DIR','CARGO_INCREMENTAL','SOURCE_DATE_EPOCH')) {
    $saved[$variable] = [Environment]::GetEnvironmentVariable($variable)
}

function New-LinuxExecutable([string]$Folder) {
    $checkout = Join-Path $scratch $Folder
    New-Item -ItemType Directory -Path $checkout -Force | Out-Null
    foreach ($item in $sourceEntries) {
        Copy-Item -LiteralPath (Join-Path $sourceSnapshot $item) -Destination $checkout -Recurse
    }
    $flags = @('-C','strip=symbols','-C','target-feature=+crt-static','-C','link-self-contained=yes',
               '-C','linker-flavor=ld.lld','-C',("linker=$lld"),'--cfg=curve25519_dalek_backend="serial"')
    foreach ($path in @($checkout) + $registryRoots) {
        $mapped = if ($path -ceq $checkout) { '/cairn' } else { '/registry' }
        foreach ($form in @($path,$path.Replace('\','/')) | Sort-Object -Unique) {
            $flags += "--remap-path-prefix=$form=$mapped"
        }
    }
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    $env:CARGO_TARGET_DIR = Join-Path $checkout 'obj'
    $env:CARGO_INCREMENTAL = '0'
    $env:SOURCE_DATE_EPOCH = '1794614400'
    Push-Location $checkout
    try {
        & $Cargo build --release --locked --offline --target $target --bin cairn-rust | Out-Host
        if ($LASTEXITCODE -ne 0) { throw "Linux build $Folder failed" }
    } finally { Pop-Location }
    Join-Path $env:CARGO_TARGET_DIR "$target/release/cairn-rust"
}

try {
    $first = New-LinuxExecutable 'a'
    $second = New-LinuxExecutable 'b'
} finally {
    foreach ($variable in $saved.Keys) {
        [Environment]::SetEnvironmentVariable($variable,$saved[$variable])
    }
}
$hashA = (Get-FileHash -LiteralPath $first).Hash.ToLowerInvariant()
$hashB = (Get-FileHash -LiteralPath $second).Hash.ToLowerInvariant()
if ($hashA -cne $hashB) { throw "Same-host Linux binaries differ: $hashA / $hashB" }
$elf = (& $ReadElf -h -l -d $first | Out-String)
if ($LASTEXITCODE -ne 0 -or $elf -notmatch 'ELF64' -or $elf -notmatch '(?i)x86-64' -or
    $elf -match '\bINTERP\b|\bNEEDED\b') {
    throw 'The executable must be x86-64 ELF without an interpreter or shared-library dependencies'
}

$stage = Join-Path $scratch 'stage'
$licenses = Join-Path $stage 'third-party'
New-Item -ItemType Directory -Path $licenses -Force | Out-Null
Copy-Item -LiteralPath $first,(Join-Path $root 'LICENSE'),(Join-Path $root 'LINUX.md') -Destination $stage
$demo = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'demo-linux.sh')).Replace([string][char]13,'')
[IO.File]::WriteAllText((Join-Path $stage 'demo.sh'),$demo)
$installer = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'install-linux.sh')).Replace([string][char]13,'')
[IO.File]::WriteAllText((Join-Path $stage 'install.sh'),$installer)
Copy-Item -LiteralPath $inventoryPath -Destination (Join-Path $stage 'CORE-SBOM.json')
foreach ($dependency in $selected) {
    $notices = Join-Path $licenses ($dependency.name + '-' + $dependency.version)
    New-Item -ItemType Directory -Path $notices | Out-Null
    Get-ChildItem -LiteralPath (Split-Path -Parent $dependency.manifest_path) -File |
        Where-Object { $_.Name -match '^(license|copying|notice|unlicense)([._-]|$)' } |
        Copy-Item -Destination $notices
    @($dependency.license,('https://crates.io/crates/' + $dependency.name)) |
        Set-Content -Encoding utf8 (Join-Path $notices 'licence-source.txt')
}
$rustNotices = Join-Path $sysroot 'share/doc/rust'
$standardLicenses = @((Join-Path $rustNotices 'licenses'),(Join-Path $rustNotices 'COPYRIGHT-library.html'))
Copy-Item -LiteralPath $standardLicenses -Destination $licenses -Recurse
& (Join-Path $PSScriptRoot 'privacy.ps1') -Path $stage | Out-Host
$manifest = @(Get-ChildItem -LiteralPath $stage -Recurse -File | Sort-Object FullName | ForEach-Object {
    $name = [IO.Path]::GetRelativePath($stage,$_.FullName).Replace('\','/')
    $hash = (Get-FileHash -LiteralPath $_.FullName).Hash.ToLowerInvariant()
    "$hash  $name"
})
$newline = [string][char]10
[IO.File]::WriteAllText((Join-Path $stage 'SHA256SUMS'),(($manifest -join $newline) + $newline))

$tempArchive = Join-Path $scratch 'payload.tar.gz'
$stream = [IO.File]::Open($tempArchive,[IO.FileMode]::CreateNew)
try {
    $gzip = [IO.Compression.GZipStream]::new($stream,[IO.Compression.CompressionLevel]::Optimal,$true)
    try {
        $tar = [System.Formats.Tar.TarWriter]::new($gzip,[System.Formats.Tar.TarEntryFormat]::Ustar,$true)
        try {
            foreach ($file in Get-ChildItem -LiteralPath $stage -Recurse -File | Sort-Object FullName) {
                $name = [IO.Path]::GetRelativePath($stage,$file.FullName).Replace('\','/')
                $entry = [System.Formats.Tar.UstarTarEntry]::new([System.Formats.Tar.TarEntryType]::RegularFile,"Cairn-Rust-0.3-linux-x64/$name")
                $entry.ModificationTime = [DateTimeOffset]::FromUnixTimeSeconds(1794614400)
                $entry.Mode = if ($name -cin @('cairn-rust','demo.sh','install.sh')) { [IO.UnixFileMode]493 } else { [IO.UnixFileMode]420 }
                $payload = [IO.File]::OpenRead($file.FullName)
                try { $entry.DataStream = $payload; $tar.WriteEntry($entry) } finally { $payload.Dispose() }
            }
        } finally { $tar.Dispose() }
    } finally { $gzip.Dispose() }
} finally { $stream.Dispose() }

New-Item -ItemType Directory -Path (Split-Path -Parent $archivePath) -Force | Out-Null
Move-Item -LiteralPath $tempArchive -Destination $archivePath
$digest = (Get-FileHash -LiteralPath $archivePath).Hash.ToLowerInvariant()
[IO.File]::WriteAllText($sumPath,("$digest  " + (Split-Path -Leaf $archivePath) + $newline))
[ordered]@{target=$target;binarySha256=$hashA;archiveSha256=$digest;staticElf=$true;
    sameHostBinaryReproducible=$true;files=$manifest.Count+1;archive=(Split-Path -Leaf $archivePath)} | ConvertTo-Json
