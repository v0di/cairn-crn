param(
    [Parameter(Mandatory)][string]$LegacyInstaller,
    [Parameter(Mandatory)][string]$LegacyMetadata,
    [Parameter(Mandatory)][string]$FixtureInstaller,
    [Parameter(Mandatory)][string]$RunDirectory
)
$ErrorActionPreference = 'Stop'
$fixture = Get-Item -LiteralPath $FixtureInstaller
if ($fixture.Name -cne 'Cairn-Windows-Setup-TEST-ONLY.exe') { throw 'A test-only installer is required' }
$next = Get-Content -LiteralPath (Join-Path $fixture.DirectoryName 'installer.json') -Raw | ConvertFrom-Json
$previous = Get-Content -LiteralPath $LegacyMetadata -Raw | ConvertFrom-Json
$legacy = (Resolve-Path -LiteralPath $LegacyInstaller).Path
if ($previous.payloadId -cnotmatch '^[0-9a-f]{16}$' -or $previous.version -cnotmatch '^\d+\.\d+\.\d+$' -or
    (Get-FileHash -LiteralPath $legacy).Hash -ine $previous.sha256) { throw 'Unexpected legacy release fixture' }
$root = [IO.Path]::GetFullPath($RunDirectory, (Get-Location).Path)
if (Test-Path -LiteralPath $root) { throw 'Choose a new legacy fixture directory' }
New-Item -ItemType Directory -Path $root | Out-Null
$install = Join-Path $root 'é older installed Cairn (100%)'
$fixtureHome = 'HKCU:\Software\CairnInstallerFixture'
if (Test-Path -LiteralPath $fixtureHome) { throw 'A registry fixture already exists' }
$uninstall = Join-Path $fixtureHome 'Uninstall'
$key = Join-Path $uninstall "Cairn-$($previous.payloadId)"
$programs = Join-Path ([Environment]::GetFolderPath('Programs')) 'Cairn Setup Fixture'
$desktop = Join-Path ([Environment]::GetFolderPath('DesktopDirectory')) 'Cairn Setup Fixture'
if ((Test-Path -LiteralPath $programs) -or (Test-Path -LiteralPath $desktop)) {
    throw 'A shortcut fixture already exists'
}
$origin = "Cairn $($previous.version) ($($previous.payloadId))"
$menuDir = Join-Path $programs $origin
$menuLink = Join-Path $menuDir 'Cairn Wallet.lnk'
$desktopLink = Join-Path $desktop "$origin Wallet.lnk"
$newMenuDir = Join-Path $programs 'Cairn'
$newMenuLink = Join-Path $newMenuDir "Cairn Wallet $($next.version).lnk"
$newDesktopLink = Join-Path $desktop "Cairn Wallet $($next.version).lnk"

function Run-Setup([string]$Executable, [string]$Arguments) {
    (Start-Process -FilePath $Executable -ArgumentList $Arguments -WindowStyle Hidden -Wait -PassThru).ExitCode
}
function Write-Shortcut([string]$Path, [string]$Target) {
    $shell = New-Object -ComObject WScript.Shell
    $link = $shell.CreateShortcut($Path)
    $link.TargetPath = $Target
    $link.Save()
}

try {
    if ((Run-Setup $legacy "/S /NOINTEGRATION /COMPONENTS=1 /D=$install") -ne 0) { throw 'Legacy install failed' }
    $wallet = Join-Path $install 'cairn-wallet-desktop.exe'
    $oldSum = (Get-FileHash -LiteralPath $wallet).Hash
    if ((Get-Content -LiteralPath (Join-Path $install 'Cairn.build') -Raw) -cne $previous.payloadId) { throw 'Unexpected legacy marker' }
    Set-Content -LiteralPath (Join-Path $install 'keep.txt') -Value 'Preserve through upgrade'
    New-Item -Path $key -Force | Out-Null
    New-ItemProperty -LiteralPath $key -Name InstallLocation -Value $install | Out-Null
    New-ItemProperty -LiteralPath $key -Name DisplayVersion -Value $previous.version | Out-Null
    New-Item -ItemType Directory -Path $menuDir -Force | Out-Null
    New-Item -ItemType Directory -Path $desktop | Out-Null
    Write-Shortcut $menuLink $wallet
    Write-Shortcut $desktopLink $wallet
    $other = Join-Path $install 'keep.txt'
    Write-Shortcut $newDesktopLink $other
    if ((Run-Setup $fixture.FullName '/S') -eq 0) { throw 'Setup accepted a foreign shortcut' }
    if ((Get-FileHash -LiteralPath $wallet).Hash -ne $oldSum) { throw 'A shortcut conflict replaced the original executable' }
    $shell = New-Object -ComObject WScript.Shell
    if ($shell.CreateShortcut($newDesktopLink).TargetPath -ine $other) { throw 'Setup rewrote the conflicting shortcut' }
    Remove-Item -LiteralPath $newDesktopLink
    # No directory or component options. Setup must use the prior registered path and choices.
    if ((Run-Setup $fixture.FullName '/S') -ne 0) { throw 'Automatic legacy upgrade failed' }
    $reg = Get-ItemProperty -LiteralPath $key
    if ($reg.InstallLocation -cne $install -or $reg.DisplayVersion -cne $next.version -or
        @(Get-ChildItem -LiteralPath $uninstall).Count -ne 1) { throw 'Setup did not update the existing Windows registration' }
    if ((Get-Content -LiteralPath (Join-Path $install 'Cairn.build') -Raw) -cne $next.payloadId) {
        throw 'Setup did not install the new payload'
    }
    if ((Get-FileHash -LiteralPath $wallet).Hash -eq $oldSum) { throw 'Legacy executable was not replaced' }
    $manifestLine = Get-Content -LiteralPath (Join-Path $install 'SHA256SUMS') |
        Where-Object { $_ -match '^[0-9a-f]{64}  cairn-wallet-desktop\.exe$' }
    if (!$manifestLine -or (Get-FileHash -LiteralPath $wallet).Hash -ine $manifestLine.Substring(0,64)) {
        throw 'Installed replacement does not match the release payload'
    }
    if (@(Get-ChildItem -LiteralPath $install -Filter '*.exe').Count -ne 2) { throw 'Legacy component choices were lost' }
    if ((Test-Path -LiteralPath $menuLink) -or (Test-Path -LiteralPath $desktopLink)) { throw 'Stale shortcuts remain' }
    if (!(Test-Path -LiteralPath $newMenuLink) -or !(Test-Path -LiteralPath $newDesktopLink)) { throw 'Shortcut choices were lost' }
    if ((Get-Item $wallet).VersionInfo.ProductVersion -cne $next.version) { throw 'Stale executable version metadata' }
    if ((Run-Setup $fixture.FullName '/S') -ne 0) { throw 'Repair of renamed shortcuts failed' }
    $shell = New-Object -ComObject WScript.Shell
    foreach ($path in $newMenuLink, $newDesktopLink) {
        if ($shell.CreateShortcut($path).TargetPath -ine $wallet) { throw 'Shortcut points outside the upgraded install' }
    }
    if ((Get-Content -LiteralPath (Join-Path $install 'keep.txt') -Raw).Trim() -cne 'Preserve through upgrade') {
        throw 'Setup changed an unrelated file'
    }
    $locked = [IO.File]::Open($wallet,'Open','Read','Read')
    try {
        if ((Run-Setup $fixture.FullName '/S /TESTUNINSTALL') -eq 0) { throw 'Setup removed a locked installation' }
        if (!(Test-Path $newDesktopLink) -or !(Test-Path $wallet)) { throw 'Refused uninstall lost installed files' }
    } finally { $locked.Dispose() }
    if ((Run-Setup $fixture.FullName '/S /TESTUNINSTALL') -ne 0) { throw 'Setup uninstall failed' }
    if ((Get-Content -LiteralPath (Join-Path $install 'keep.txt') -Raw).Trim() -cne 'Preserve through upgrade') {
        throw 'Uninstall removed unrelated files'
    }
    foreach ($path in $key, $menuLink, $desktopLink, $newMenuLink, $newDesktopLink, $wallet) {
        if (Test-Path -LiteralPath $path) { throw 'Upgraded uninstall left stale integration or executable' }
    }
    'Passed automatic legacy discovery, upgrade at the original Unicode path, exact payload checks, retained choices, registration and shortcut cleanup.'
} finally {
    # Only fixture names are eligible for cleanup. The install and sentinel remain as evidence.
    foreach ($path in $menuLink, $desktopLink, $newMenuLink, $newDesktopLink, $key) {
        if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -ErrorAction Stop }
    }
    foreach ($path in $menuDir, $newMenuDir, $programs, $desktop, $uninstall, $fixtureHome) {
        if ((Test-Path -LiteralPath $path) -and !@(Get-ChildItem -LiteralPath $path -Force).Count) {
            Remove-Item -LiteralPath $path -ErrorAction Stop
        }
    }
}
