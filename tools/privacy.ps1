param([Parameter(Mandatory)][string]$Path)
$ErrorActionPreference = 'Stop'

$maxFileSize = 128MB
$maxScanSize = 512MB
$maxEntries = 16384
$maxArchiveDepth = 3
$forbidden = '^\.(cpw|idn|wallet|redb|db|sqlite|token|pem|key|p12|keystore|js|mjs|cjs)$'
$zipTypes = '.zip', '.apk', '.aab', '.ipa', '.msix'
$operatorPath = '(?i)(?:[a-z]:[\\/](?:users|documents and settings)[\\/][^\\\s/]+|/(?:Users|home)/[^/\s]+/)'
$secret = '(?i)-----BEGIN (?:[A-Z ]*PRIVATE KEY|CERTIFICATE)-----\s+[A-Za-z0-9+/=\r\n]{32,}|gh[pousr]_[A-Za-z0-9]{30,}|AKIA[0-9A-Z]{16}'
$scan = @{ entries = 0; bytes = 0L }

function Test-Entry([string]$Name, [long]$Size) {
    $extension = [IO.Path]::GetExtension($Name)
    if ($extension -match $forbidden) {
        throw "Unexpected file type in package: $extension"
    }
    if ($Size -lt 0 -or $Size -gt $maxFileSize) {
        throw 'Package entry exceeds the privacy scan size limit'
    }
    $scan.entries++
    $scan.bytes += $Size
    if ($scan.entries -gt $maxEntries -or $scan.bytes -gt $maxScanSize) {
        throw 'Package exceeds the privacy scan expansion limit'
    }
}

function Test-Content([string]$Name, [byte[]]$Bytes, [int]$Depth) {
    if ($Bytes.Length -ge 8 -and
        [Text.Encoding]::ASCII.GetString($Bytes, 0, 8) -cin @('CPQWLT01','CPQIDN01')) {
        throw 'Package contains a Cairn wallet or connection identity envelope'
    }
    $latin1 = [Text.Encoding]::Latin1.GetString($Bytes)
    if ($latin1 -match $operatorPath -or $latin1 -match $secret) {
        throw 'Artifact contains a machine path or secret-like data'
    }
    foreach ($offset in 0, 1) {
        if ($Bytes.Length -le $offset) { continue }
        $utf16 = [Text.Encoding]::Unicode.GetString($Bytes, $offset, $Bytes.Length - $offset)
        if ($utf16 -match $operatorPath -or $utf16 -match $secret) {
            throw 'Artifact contains a machine path or secret-like data'
        }
    }
    if ([IO.Path]::GetExtension($Name) -notin $zipTypes) { return }
    if ($Depth -ge $maxArchiveDepth) { throw 'Package exceeds the privacy scan archive depth' }
    $stream = [IO.MemoryStream]::new($Bytes, $false)
    try {
        $zip = [IO.Compression.ZipArchive]::new($stream, [IO.Compression.ZipArchiveMode]::Read)
        try {
            foreach ($entry in $zip.Entries) {
                $member = $entry.FullName
                if ($member.StartsWith('/') -or $member.Contains('\') -or
                    $member.Contains(':') -or ($member -split '/') -contains '..') {
                    throw 'Package contains an unsafe archive member path'
                }
                if ($member.EndsWith('/')) { continue }
                Test-Entry $member $entry.Length
                $contents = [byte[]]::new([int]$entry.Length)
                $inputStream = $entry.Open()
                try {
                    $inputStream.ReadExactly($contents, 0, $contents.Length)
                    if ($inputStream.ReadByte() -ne -1) {
                        throw 'Package member exceeds its declared length'
                    }
                } finally { $inputStream.Dispose() }
                Test-Content $member $contents ($Depth + 1)
            }
        } finally { $zip.Dispose() }
    } finally { $stream.Dispose() }
}

$files = @(Get-ChildItem -LiteralPath $Path -File -Recurse)
if (!$files.Count) { throw 'Privacy scan requires an existing artifact with files' }
foreach ($file in $files) {
    if ($file.Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw 'Package contains a linked file'
    }
    $inputStream = [IO.File]::OpenRead($file.FullName)
    try {
        Test-Entry $file.Name $inputStream.Length
        $contents = [byte[]]::new([int]$inputStream.Length)
        $inputStream.ReadExactly($contents, 0, $contents.Length)
        if ($inputStream.ReadByte() -ne -1) {
            throw 'Package entry changed during privacy scan'
        }
    } finally { $inputStream.Dispose() }
    Test-Content $file.Name $contents 0
}
[ordered]@{files=$files.Count; entries=$scan.entries; findings=0} | ConvertTo-Json -Compress
