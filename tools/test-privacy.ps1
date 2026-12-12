param([Parameter(Mandatory)][string]$RunDirectory)

$ErrorActionPreference = 'Stop'
$scanner = Join-Path $PSScriptRoot 'privacy.ps1'
$root = (New-Item -ItemType Directory -Path $RunDirectory).FullName

function New-Case([string]$Name) {
    (New-Item -ItemType Directory -Path (Join-Path $root $Name)).FullName
}

function Write-ZipFixture([string]$Path, [string]$Entry, [byte[]]$Bytes) {
    $zip = [IO.Compression.ZipFile]::Open($Path, [IO.Compression.ZipArchiveMode]::Create)
    try {
        $stream = $zip.CreateEntry($Entry, [IO.Compression.CompressionLevel]::Optimal).Open()
        try { $stream.Write($Bytes, 0, $Bytes.Length) }
        finally { $stream.Dispose() }
    } finally { $zip.Dispose() }
}

function Confirm-Rejected([string]$Directory, [string]$ExpectedError) {
    try {
        $null = & $scanner -Path $Directory
    } catch {
        if ($_.Exception.Message -like $ExpectedError) { return }
        throw
    }
    throw "Expected the privacy check to reject test case $(Split-Path -Leaf $Directory)"
}

$safe = New-Case 'public'
Write-ZipFixture (Join-Path $safe 'documentation.zip') 'README.md' ([Text.Encoding]::UTF8.GetBytes('Public example endpoint 192.0.2.1:39491'))
$clean = & $scanner -Path $safe | ConvertFrom-Json
if ($clean.findings -ne 0 -or $clean.entries -ne 2) { throw 'The clean ZIP did not verify' }

$wallet = New-Case 'wallet-extension'
[IO.File]::WriteAllText((Join-Path $wallet 'synthetic.cpw'), 'Synthetic wallet file fixture')
Confirm-Rejected $wallet 'Unexpected file type in package: .cpw'

$identity = New-Case 'identity-extension'
[IO.File]::WriteAllText((Join-Path $identity 'synthetic.idn'), 'Synthetic identity file fixture')
Confirm-Rejected $identity 'Unexpected file type in package: .idn'

$renamed = New-Case 'renamed-envelope'
[IO.File]::WriteAllText((Join-Path $renamed 'document.txt'), 'CPQWLT01 mock envelope with no private data')
Confirm-Rejected $renamed 'Package contains a Cairn wallet or connection identity envelope'

$compressed = New-Case 'compressed-machine-path'
$syntheticPath = 'C:\' + 'Users\' + 'generic-fixture-home\private-data.txt'
$oddUtf16 = [byte[]](@(7) + [Text.Encoding]::Unicode.GetBytes($syntheticPath))
Write-ZipFixture (Join-Path $compressed 'documentation.zip') 'metadata.txt' $oddUtf16
Confirm-Rejected $compressed 'Artifact contains a machine path or secret-like data'

$member = New-Case 'unsafe-member'
Write-ZipFixture (Join-Path $member 'documentation.zip') '../outside.txt' ([byte[]]@(1, 2, 3))
Confirm-Rejected $member 'Package contains an unsafe archive member path'

[ordered]@{ checks = 6; findings = 0 } | ConvertTo-Json -Compress
