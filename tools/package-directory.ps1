param([Parameter(Mandatory=$true)][string]$Directory,[Parameter(Mandatory=$true)][string]$Output)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem
$source=(Resolve-Path -LiteralPath $Directory).Path.TrimEnd('\','/')
$destination=[IO.Path]::GetFullPath($Output)
if(Test-Path -LiteralPath $destination){throw 'Choose a new archive name; existing artifacts are preserved'}
if($destination.StartsWith($source+[IO.Path]::DirectorySeparatorChar,[StringComparison]::OrdinalIgnoreCase)){throw 'Archive output must be outside its source directory'}
$entries=@(Get-ChildItem -LiteralPath $source -Recurse -Force)
if($entries.Count -gt 20000){throw 'Archive object bound exceeded'}
foreach($item in $entries){if($item.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Archive symlink/reparse point rejected'}}
$prefix=$source+[IO.Path]::DirectorySeparatorChar
$files=@($entries|Where-Object {-not $_.PSIsContainer}|Sort-Object FullName -CaseSensitive)
$total=0L
foreach($item in $files){
  if(-not $item.FullName.StartsWith($prefix,[StringComparison]::OrdinalIgnoreCase)){throw 'Archive path escaped source'}
  $total+=$item.Length
  if($item.Length -gt 268435456 -or $total -gt 1073741824){throw 'Archive byte bound exceeded'}
}
$parent=[IO.Path]::GetDirectoryName($destination)
[IO.Directory]::CreateDirectory($parent)|Out-Null
$temporary=Join-Path $parent ('.package-'+[Guid]::NewGuid().ToString('N')+'.tmp')
$fileStream=[IO.File]::Open($temporary,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
try{
  $zip=[IO.Compression.ZipArchive]::new($fileStream,[IO.Compression.ZipArchiveMode]::Create,$true)
  try{
    foreach($file in $files){
      $relative=$file.FullName.Substring($prefix.Length).Replace('\','/')
      $entry=$zip.CreateEntry($relative,[IO.Compression.CompressionLevel]::Optimal)
      $entry.LastWriteTime=[DateTimeOffset]::new(2000,1,1,0,0,0,[TimeSpan]::Zero)
      $entry.ExternalAttributes=0
      $inputFile=[IO.File]::OpenRead($file.FullName);$outputStream=$entry.Open()
      try{$inputFile.CopyTo($outputStream)}finally{$inputFile.Dispose();$outputStream.Dispose()}
    }
  }finally{$zip.Dispose()}
  $fileStream.Flush($true)
}finally{$fileStream.Dispose()}
# Single-file rename only; no recursive deletion/move or shell command construction.
Move-Item -LiteralPath $temporary -Destination $destination
@{artifact=[IO.Path]::GetFileName($destination);files=$files.Count;uncompressedBytes=$total;sha256=(Get-FileHash -LiteralPath $destination -Algorithm SHA256).Hash.ToLower();scope='Normalized ZIP on this Windows/.NET host; compare repeated outputs before claiming reproducibility'}|ConvertTo-Json -Compress
