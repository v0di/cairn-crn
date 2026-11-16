param(
    [Parameter(Mandatory = $true)][string]$InputDirectory,
    [Parameter(Mandatory = $true)][string]$OutputFile,
    [string]$Prefix = ''
)
$ErrorActionPreference = 'Stop'
$workspaceDirectory = (Get-Location).Path
$sourceDirectory = (Resolve-Path -LiteralPath $InputDirectory).Path.TrimEnd('\', '/')
$archiveFile = [System.IO.Path]::GetFullPath($OutputFile)
if (-not $archiveFile.StartsWith($workspaceDirectory + [System.IO.Path]::DirectorySeparatorChar, [System.StringComparison]::OrdinalIgnoreCase)) { throw 'Archive output must remain in the workspace' }
if ($archiveFile.StartsWith($sourceDirectory + [System.IO.Path]::DirectorySeparatorChar, [System.StringComparison]::OrdinalIgnoreCase)) { throw 'Archive cannot include itself' }
if (Test-Path -LiteralPath $archiveFile) { throw 'Choose a new output file; existing archives are not overwritten' }
if ($Prefix -match '[\\:]|(^|/)\.\.(/|$)|^/') { throw 'Invalid archive prefix' }
$entries = @(Get-ChildItem -LiteralPath $sourceDirectory -Recurse -Force)
foreach ($entry in $entries) { if ($entry.Attributes -band [System.IO.FileAttributes]::ReparsePoint) { throw 'Archive symlinks are forbidden' } }
[string[]]$files = @($entries | Where-Object { -not $_.PSIsContainer } | ForEach-Object { $_.FullName })
[System.Array]::Sort($files, [System.StringComparer]::Ordinal)
Add-Type -AssemblyName System.IO.Compression
$stream = [System.IO.File]::Open($archiveFile, [System.IO.FileMode]::CreateNew)
$archive = [System.IO.Compression.ZipArchive]::new($stream, [System.IO.Compression.ZipArchiveMode]::Create, $false)
try {
    foreach ($file in $files) {
        $relative = $file.Substring($sourceDirectory.Length + 1).Replace('\', '/')
        $name = if ($Prefix) { $Prefix.TrimEnd('/') + '/' + $relative } else { $relative }
        $entry = $archive.CreateEntry($name, [System.IO.Compression.CompressionLevel]::Optimal)
        $entry.LastWriteTime = [System.DateTimeOffset]::new(2000, 1, 1, 0, 0, 0, [System.TimeSpan]::Zero)
        $entry.ExternalAttributes = 0
        $inputStream = [System.IO.File]::OpenRead($file)
        $outputStream = $entry.Open()
        try { $inputStream.CopyTo($outputStream, 65536) } finally { $outputStream.Dispose(); $inputStream.Dispose() }
    }
} finally { $archive.Dispose(); $stream.Dispose() }
Get-FileHash -LiteralPath $archiveFile -Algorithm SHA256 | Select-Object Hash, Path | ConvertTo-Json -Compress
