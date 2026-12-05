param([string]$Destination)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$release = Get-Content -LiteralPath (Join-Path $root 'wallet-release.json') -Raw | ConvertFrom-Json
$directory = if ($Destination) {
    [IO.Path]::GetFullPath($Destination, (Get-Location).ProviderPath)
} else {
    Join-Path $root "dist/Cairn-iOS-$($release.version)-source"
}
$items = @('src','Cargo.toml','Cargo.lock','rust-toolchain.toml','LICENSE','mobile/README.md',
           'branding','clients/ios','mobile/rust/src','mobile/rust/Cargo.toml','mobile/rust/Cargo.lock','wallet-release.json',
           'wallet-ui/assets/Phosphor-Fill.ttf','wallet-ui/assets/LICENSE-Phosphor.txt')
if (Test-Path -LiteralPath $directory) { throw 'Choose a new source staging directory' }
New-Item -ItemType Directory -Force -Path $directory | Out-Null
$files = foreach ($entry in $items) {
    $name = Join-Path $root $entry
    if (Test-Path -LiteralPath $name -PathType Container) {
        Get-ChildItem -LiteralPath $name -Recurse -File
    } else { Get-Item -LiteralPath $name }
}
$paths = @($files | Sort-Object FullName)
foreach ($file in $paths) {
    if ($file.Attributes -band [IO.FileAttributes]::ReparsePoint -or $file.Extension -in '.js','.mjs','.wallet','.token','.p12') {
        throw 'Unexpected file in iOS source'
    }
    $relative = [IO.Path]::GetRelativePath($root,$file.FullName)
    if ($relative -match '(DerivedData|xcuserdata|\.git)(/|\\|$)') { throw 'Unexpected generated content' }
    $out = Join-Path $directory $relative
    New-Item -ItemType Directory -Force (Split-Path -Parent $out) | Out-Null
    Copy-Item -LiteralPath $file.FullName -Destination $out
}
& "$PSScriptRoot/privacy.ps1" -Path $directory | Out-Host
$zipPath = "$directory.zip"
$stream = [IO.File]::Open($zipPath,[IO.FileMode]::CreateNew)
try {
    $zip = [IO.Compression.ZipArchive]::new($stream,[IO.Compression.ZipArchiveMode]::Create,$true)
    try {
        foreach ($file in $paths) {
            $relative = [IO.Path]::GetRelativePath($root,$file.FullName).Replace('\','/')
            $entry = $zip.CreateEntry($relative,[IO.Compression.CompressionLevel]::Optimal)
            $entry.LastWriteTime = [DateTimeOffset]::Parse('2026-11-14T00:00:00Z')
            $output = $entry.Open()
            try {
                $input = [IO.File]::OpenRead($file.FullName)
                try { $input.CopyTo($output) } finally { $input.Dispose() }
            } finally { $output.Dispose() }
        }
    } finally { $zip.Dispose() }
} finally { $stream.Dispose() }
$hash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
"$hash  $([IO.Path]::GetFileName($zipPath))" | Set-Content -Encoding utf8NoBOM -LiteralPath "$zipPath.sha256"
[ordered]@{files=$paths.Count;sha256=$hash;sourceArchive=$true;compiledApplication=$false} | ConvertTo-Json
