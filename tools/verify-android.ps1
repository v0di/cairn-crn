param(
    [Parameter(Mandatory)][string]$Ndk,
    [string]$Directory,
    [string]$BundleTool,
    [string]$Evidence
)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$release = Get-Content -LiteralPath (Join-Path $root 'wallet-release.json') -Raw | ConvertFrom-Json
if (!$Directory) { $Directory = "dist/Cairn-Android-$($release.version)" }
if (!$Evidence) { $Evidence = "evidence/wallet-$($release.version.Replace('.',''))-android-artifacts.json" }
$directoryPath = [IO.Path]::GetFullPath($Directory,$root)
$elf = Join-Path (Resolve-Path -LiteralPath $Ndk).Path 'toolchains/llvm/prebuilt/windows-x86_64/bin/llvm-objdump.exe'
$binaryTools = Join-Path $env:ANDROID_HOME 'build-tools/36.0.0'
$scratch = Join-Path $root ('var/zip-' + [Guid]::NewGuid().ToString('N').Substring(0,12))
New-Item -ItemType Directory -Path $scratch | Out-Null
$found = @()
$approvedLibraries = @('libcairn_mobile.so','libimage_processing_util_jni.so','libsurface_util_jni.so')
foreach ($item in @('Cairn-Wallet-rustdev.apk','Cairn-Wallet-unsigned.aab')) {
    $file = Join-Path $directoryPath $item
    $archive = [IO.Compression.ZipFile]::OpenRead($file)
    $signatures = @()
    $abis = @()
    $libraries = @()
    try {
        $names = [System.Collections.Generic.HashSet[string]]::new([StringComparer]::Ordinal)
        if ($archive.Entries.Count -gt 8192) { throw 'Archive entry limit' }
        foreach ($entry in $archive.Entries) {
            if (!$names.Add($entry.FullName) -or $entry.FullName -match '(^/|\.{2}(/|$)|\\|:)' -or $entry.Length -gt 32MB) {
                throw 'Invalid Android entry'
            }
            if ($entry.FullName -match '\.(js|mjs|cjs|wallet|redb|sqlite|pem|p12|keystore|token|crt|key)$') {
                throw "Unexpected payload $($entry.FullName)"
            }
            if ($entry.FullName -match '^META-INF/[^/]+\.(RSA|DSA|EC|SF)$') { $signatures += $entry.FullName }
            if ($entry.Length -eq 0) { continue }
            $bytes = [byte[]]::new($entry.Length)
            $source = $entry.Open()
            try { $source.ReadExactly($bytes) } finally { $source.Dispose() }
            $text = [Text.Encoding]::Latin1.GetString($bytes)
            if ($text -match '(?i)([A-Z]:[\\/]+Users[\\/]+[^\s\\/]+|/(home|Users)/[^/\s]+/|-----BEGIN [A-Z ]*PRIVATE KEY-----|gh[pousr]_[A-Za-z0-9]{30,})') {
                throw "Android payload contains private or machine-specific data: $($entry.FullName)"
            }
            if ($entry.FullName -match '\.so$') {
                if ($entry.FullName -cnotmatch '^(?:base/)?lib/(arm64-v8a|x86_64)/([a-z_]+\.so)$' -or
                    $Matches[2] -cnotin $approvedLibraries) {
                    throw "Unreviewed native payload $($entry.FullName)"
                }
                $abi = $Matches[1]
                $nativeName = $Matches[2]
                $libraries += "$abi/$nativeName"
                if ($nativeName -ceq 'libcairn_mobile.so') { $abis += $abi }
                $library = Join-Path $scratch ($item + '-' + $abi + '-' + $nativeName)
                [IO.File]::WriteAllBytes($library,$bytes)
                $segments = & $elf -p $library | Where-Object { $_ -match '^\s*LOAD\s+' }
                if ($LASTEXITCODE -ne 0 -or @($segments).Count -eq 0) { throw 'ELF segments unavailable' }
                foreach ($segment in $segments) {
                    if ($segment -notmatch 'align 2\*\*(\d+)' -or [int]$Matches[1] -lt 14) { throw 'ELF segment under 16 KiB alignment' }
                }
            }
        }
        if (@($abis | Sort-Object -Unique).Count -ne 2) { throw 'Expected ARM64 and x86_64 native libraries' }
        foreach ($abi in $abis) {
            foreach ($nativeName in $approvedLibraries) {
                if ("$abi/$nativeName" -cnotin $libraries) { throw "Missing reviewed library $abi/$nativeName" }
            }
        }
        if ($item.EndsWith('.aab') -and $signatures.Count) { throw 'Owner signing appeared in the unsigned bundle' }
    } finally { $archive.Dispose() }
    $found += [ordered]@{artifact=$item;entries=$names.Count;abis=$abis;nativeLibraries=$libraries;
        sha256=(Get-FileHash -LiteralPath $file).Hash.ToLowerInvariant()}
}
$apk = Join-Path $directoryPath 'Cairn-Wallet-rustdev.apk'
& (Join-Path $binaryTools 'zipalign.exe') -c -P 16 4 $apk
if ($LASTEXITCODE -ne 0) { throw 'APK container alignment failed' }
& (Join-Path $binaryTools 'apksigner.bat') verify $apk
if ($LASTEXITCODE -ne 0) { throw 'APK signature failed' }
$validatedBundle = $false
if ($BundleTool) {
    $java = Join-Path $env:JAVA_HOME 'bin/java.exe'
    $bundle = "--bundle=$(Join-Path $directoryPath 'Cairn-Wallet-unsigned.aab')"
    & $java -jar $BundleTool validate $bundle | Out-Host
    if ($LASTEXITCODE -ne 0) { throw 'Android bundle validation failed' }
    $config = @(& $java -jar $BundleTool dump config $bundle)
    if ($LASTEXITCODE -ne 0 -or -not ($config -match 'PAGE_ALIGNMENT_16K')) {
        throw 'Android bundle does not request 16 KiB alignment'
    }
    $validatedBundle = $true
}
$proof = [ordered]@{artifacts=$found;apkSignature=$true;alignment16K=$true;bundletoolValidated=$validatedBundle}
$result = ConvertTo-Json -InputObject $proof -Depth 7
$evidencePath = [IO.Path]::GetFullPath($Evidence,$root)
New-Item -ItemType Directory -Force -Path (Split-Path -Parent $evidencePath) | Out-Null
$result | Set-Content -Encoding utf8 -LiteralPath $evidencePath
$result
