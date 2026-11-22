[CmdletBinding()]
param(
    [ValidateSet('Windows','iOS-source')][string]$Platform,
    [string]$DesktopBinary,
    [string]$Cargo = 'cargo',
    [string]$Target = 'x86_64-pc-windows-gnu'
)
$ErrorActionPreference = 'Stop'
$repository = (Resolve-Path -LiteralPath (Split-Path -Parent $PSScriptRoot)).Path
Push-Location -LiteralPath $repository
try {
    $destination = Join-Path $repository "dist/Cairn-Workspace-$Platform-0.5.0"
    if (Test-Path -LiteralPath $destination) { throw 'Choose an unused candidate output directory' }
    New-Item -ItemType Directory -Path $destination | Out-Null
    if ($Platform -eq 'Windows') {
        if (!$DesktopBinary) { throw 'Provide the verified workspace executable path' }
        $executable = Get-Item -LiteralPath $DesktopBinary
        if ($executable.Name -cne 'cairn-workspace-desktop.exe') { throw 'Unexpected desktop executable' }
        Copy-Item -LiteralPath $executable.FullName -Destination $destination
        Copy-Item -LiteralPath 'LICENSE','clients/README.md' -Destination $destination
        $stream = & $Cargo metadata --locked --offline --manifest-path clients/desktop/Cargo.toml --filter-platform $Target --format-version 1
        if ($LASTEXITCODE -ne 0) { throw 'Dependency metadata unavailable' }
        $manifest = $stream | ConvertFrom-Json
        $crates = @($manifest.packages | Where-Object source | Sort-Object name,version)
        foreach ($item in $crates) {
            $licences = Join-Path $destination "third-party/$($item.name)-$($item.version)"
            New-Item -ItemType Directory -Path $licences -Force | Out-Null
            Get-ChildItem -LiteralPath (Split-Path -Parent $item.manifest_path) -File |
                Where-Object { $_.Name -match '^(license|licence|copying|notice|unlicense)([._-]|$)' } |
                Copy-Item -Destination $licences
        }
        [ordered]@{
            lockSha256=(Get-FileHash -Algorithm SHA256 -LiteralPath 'clients/desktop/Cargo.lock').Hash.ToLowerInvariant()
            target=$Target
            dependencies=@($crates | ForEach-Object {
                [ordered]@{name=$_.name;version=$_.version;licence=$_.license;source=$_.source}
            })
        } | ConvertTo-Json -Depth 5 | Set-Content -Encoding utf8NoBOM -LiteralPath (Join-Path $destination 'SBOM.json')
    } else {
        $sources = 'LICENSE','Cargo.toml','Cargo.lock','rust-toolchain.toml','BUILD.md','src','tests','examples'
        Copy-Item -LiteralPath $sources -Destination $destination -Recurse
        $clients = Join-Path $destination 'clients'
        $mobile = Join-Path $destination 'mobile/rust'
        New-Item -ItemType Directory -Path $clients,$mobile -Force | Out-Null
        Copy-Item -LiteralPath 'clients/ios','clients/branding','clients/README.md','clients/REBUILD.md' -Destination $clients -Recurse
        Copy-Item -LiteralPath 'mobile/rust/Cargo.toml','mobile/rust/Cargo.lock','mobile/rust/src' -Destination $mobile -Recurse
    }
    & "$PSScriptRoot/privacy.ps1" -Path $destination | Out-Host
    Get-ChildItem -LiteralPath $destination -File -Recurse | Sort-Object FullName | ForEach-Object {
        $relative = [IO.Path]::GetRelativePath($destination,$_.FullName).Replace('\','/')
        $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $_.FullName).Hash.ToLowerInvariant()
        "$hash  $relative"
    } | Set-Content -Encoding utf8NoBOM -LiteralPath (Join-Path $destination 'SHA256SUMS')
    if ($Platform -eq 'iOS-source') {
        $archive = "$destination.zip"
        if (Test-Path -LiteralPath $archive) { throw 'Source archive already exists' }
        Compress-Archive -LiteralPath $destination -DestinationPath $archive
        $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $archive).Hash.ToLowerInvariant()
        "$hash  $([IO.Path]::GetFileName($archive))" | Set-Content -LiteralPath "$archive.sha256" -Encoding utf8NoBOM
    }
    Write-Output $destination
} finally { Pop-Location }
