param(
    [Parameter(Mandatory)][string]$MakeNsis,
    [Parameter(Mandatory)][string]$BinDirectory,
    [Parameter(Mandatory)][ValidatePattern('^[0-9a-f]{40}$')][string]$SourceRevision,
    [Parameter(Mandatory)][string]$Destination,
    [switch]$InstallerFixture
)

$ErrorActionPreference = 'Stop'
$repo = Split-Path -Parent $PSScriptRoot
$compiler = (Resolve-Path -LiteralPath $MakeNsis).ProviderPath
$binaries = (Resolve-Path -LiteralPath $BinDirectory).ProviderPath
$compilerVersion = (& $compiler /VERSION | Out-String).Trim()
if ($LASTEXITCODE -or $compilerVersion -cne 'v3.13') {
    throw 'Use the pinned NSIS 3.13 compiler'
}
$edition = Get-Content -LiteralPath (Join-Path $repo 'wallet-release.json') -Raw | ConvertFrom-Json
if ($edition.version -cnotmatch '^[0-9]+\.[0-9]+\.[0-9]+$') { throw 'Invalid Cairn release version' }
& (Join-Path $PSScriptRoot 'test-windows-app-icons.ps1') -BinDirectory $binaries

$products = 'cairn.exe','cairn-node.exe','cairn-wallet.exe','cairn-miner.exe',
    'cairn-wallet-desktop.exe','cairn-node-desktop.exe','cairn-miner-desktop.exe'
$target = [IO.Path]::GetFullPath($Destination, (Get-Location).ProviderPath)
if (Test-Path -LiteralPath $target) { throw 'Use a new installer output directory' }
$workspace = (New-Item -ItemType Directory -Path (Join-Path (Split-Path -Parent $target) ('.cairn-install-build-' + [Guid]::NewGuid().ToString('N'))) -Force).FullName
$payload = (New-Item -ItemType Directory -Path (Join-Path $workspace 'payload')).FullName
$output = (New-Item -ItemType Directory -Path (Join-Path $workspace 'output')).FullName
foreach ($name in $products) {
    $exe = Get-Item -LiteralPath (Join-Path $binaries $name)
    if ($exe.PSIsContainer -or ($exe.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Expected a regular executable file: $name"
    }
    if ($name -like '*-desktop.exe' -and $exe.VersionInfo.ProductVersion -cne $edition.version) {
        throw "Unexpected desktop product version for $name"
    }
    $reader = [IO.BinaryReader]::new($exe.OpenRead())
    try {
        if ($reader.BaseStream.Length -lt 70 -or $reader.ReadUInt16() -ne 0x5a4d) {
            throw "Expected a Windows executable: $name"
        }
        $reader.BaseStream.Position = 0x3c
        $pe = [long]$reader.ReadUInt32()
        if ($pe -lt 64 -or $pe + 6 -gt $reader.BaseStream.Length) { throw "Invalid executable header: $name" }
        $reader.BaseStream.Position = $pe
        if ($reader.ReadUInt32() -ne 0x00004550 -or $reader.ReadUInt16() -ne 0x8664) {
            throw "Expected a Windows x64 executable: $name"
        }
    } finally { $reader.Dispose() }
    Copy-Item -LiteralPath $exe.FullName -Destination (Join-Path $payload $name)
}
foreach ($name in 'LICENSE','README.md') {
    Copy-Item -LiteralPath (Join-Path $repo $name) -Destination (Join-Path $payload $name)
}
$managedCompiler = Join-Path $env:SystemRoot 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
if (!(Test-Path -LiteralPath $managedCompiler -PathType Leaf)) {
    throw 'The Windows .NET Framework compiler is required for the setup updater'
}
$updater = Join-Path $payload 'CairnSetupUpdate.exe'
$managedArgs = @('/nologo','/target:exe','/platform:x64','/optimize+','/warnaserror+',
    "/out:$updater",'/reference:System.Web.Extensions.dll',(Join-Path $PSScriptRoot 'windows-setup-update.cs'))
& $managedCompiler @managedArgs
if ($LASTEXITCODE -or !(Test-Path -LiteralPath $updater -PathType Leaf)) { throw 'Setup updater compilation failed' }
& (Join-Path $PSScriptRoot 'test-windows-setup-update.ps1') -Executable $updater
$fileInstaller = Join-Path $payload 'CairnInstallFiles.exe'
$fixtureCompilerOptions = @()
$fixtureSetupOptions = @()
if ($InstallerFixture) {
    $fixtureCompilerOptions += '/define:INSTALL_FIXTURE'
    $fixtureSetupOptions += '/DCAIRN_INSTALL_FIXTURE'
}
& $managedCompiler /nologo /target:exe /platform:x64 /optimize+ /warnaserror+ /reference:Microsoft.CSharp.dll @fixtureCompilerOptions "/out:$fileInstaller" (Join-Path $PSScriptRoot 'windows-install-files.cs')
if ($LASTEXITCODE -or !(Test-Path -LiteralPath $fileInstaller -PathType Leaf)) { throw 'Setup file installer compilation failed' }
$manifestPath = Join-Path $payload 'SHA256SUMS'
Get-ChildItem -LiteralPath $payload -File | Sort-Object Name | ForEach-Object {
    "$((Get-FileHash -LiteralPath $_.FullName).Hash.ToLowerInvariant())  $($_.Name)"
} | Set-Content -LiteralPath $manifestPath -Encoding ascii
& (Join-Path $PSScriptRoot 'privacy.ps1') -Path $payload | Out-Host

$build = (Get-FileHash -LiteralPath $manifestPath).Hash.Substring(0,16).ToLowerInvariant()
$name = if ($InstallerFixture) { 'Cairn-Windows-Setup-TEST-ONLY.exe' } else { 'Cairn-Windows-Setup.exe' }
$installer = Join-Path $output $name
& $compiler /V2 /WX /NOCONFIG /INPUTCHARSET UTF8 @fixtureSetupOptions "/DCAIRN_VERSION=$($edition.version)" "/DCAIRN_BUILD=$build" "/DCAIRN_PAYLOAD=$payload" "/DCAIRN_OUTPUT=$installer" (Join-Path $PSScriptRoot 'windows-installer.nsi')
if ($LASTEXITCODE -or !(Test-Path -LiteralPath $installer -PathType Leaf)) { throw 'NSIS installer compilation failed' }
if ((Get-Item -LiteralPath $installer).VersionInfo.ProductVersion -cne $edition.version) {
    throw 'Installer version metadata does not match the release'
}
$digest = (Get-FileHash -LiteralPath $installer).Hash.ToLowerInvariant()
Copy-Item -LiteralPath $manifestPath -Destination (Join-Path $output 'PAYLOAD-SHA256SUMS')
"$digest  $name" | Set-Content -LiteralPath (Join-Path $output 'SHA256SUMS') -Encoding ascii
[ordered]@{
    version = $edition.version
    sourceRevision = $SourceRevision
    payloadId = $build
    compiler = $compilerVersion
    compilerSha256 = (Get-FileHash -LiteralPath $compiler).Hash.ToLowerInvariant()
    artifact = $name
    sha256 = $digest
    signing = 'unsigned'
} | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $output 'installer.json')
& (Join-Path $PSScriptRoot 'privacy.ps1') -Path $output | Out-Host
[IO.Directory]::Move($output, $target)
"Windows installer: $name"
