param([string]$ArtifactPath,[string]$ContextFile,[switch]$SelfTest)
$ErrorActionPreference='Stop'
Add-Type -AssemblyName System.IO.Compression.FileSystem
$findings=[System.Collections.Generic.List[object]]::new()
$context=@{}
$context['local-home-path']=@([Environment]::GetFolderPath('UserProfile'))
$context['local-hostname']=@([Environment]::MachineName)
$context['local-interface-address']=@([System.Net.NetworkInformation.NetworkInterface]::GetAllNetworkInterfaces() | ForEach-Object { $_.GetIPProperties().UnicastAddresses } | ForEach-Object { $_.Address.ToString() } | Where-Object { $_ -notin @('127.0.0.1','::1') })
if($ContextFile){
  $contextInfo=Get-Item -LiteralPath $ContextFile
  if($contextInfo.Length -gt 16384){throw 'Privacy context exceeds 16 KiB'}
  $extra=[System.IO.File]::ReadAllText($contextInfo.FullName) | ConvertFrom-Json
  foreach($property in $extra.PSObject.Properties){
    if($property.Name -notmatch '^[a-z][a-z0-9-]{0,63}$' -or @($property.Value).Count -gt 64){throw 'Invalid privacy context'}
    $context[$property.Name]=@($property.Value)
  }
}
function Check-Window([string]$Label,[byte[]]$Data){
  $utf8=[System.Text.Encoding]::UTF8.GetString($Data)
  $wide=[System.Text.Encoding]::Unicode.GetString($Data)
  $hasHomeMarker=($utf8.IndexOf('Users',[StringComparison]::OrdinalIgnoreCase) -ge 0 -or $utf8.IndexOf('home',[StringComparison]::OrdinalIgnoreCase) -ge 0 -or $utf8.IndexOf('Documents and Settings',[StringComparison]::OrdinalIgnoreCase) -ge 0 -or $wide.IndexOf('Users',[StringComparison]::OrdinalIgnoreCase) -ge 0)
  if($hasHomeMarker -and ($utf8 -match '[A-Za-z]:[\\/]+(?:Users|Documents and Settings)[\\/]+[^\s<>"'']+' -or $wide -match '[A-Za-z]:[\\/]+Users[\\/]+[^\s<>"'']+' -or $utf8 -match '(?:^|[\s"''(=])/(?:home|Users)/(?!<|\$|\{|%)[^/\s]+/')){
    $findings.Add(@{file=$Label;kind='operator-home-path'})
  }
  if($utf8.Contains('-----BEGIN ') -and $utf8 -match '-----BEGIN (?:[A-Z ]*PRIVATE KEY|CERTIFICATE)-----\r?\n[A-Za-z0-9+/=\r\n]{32,}-----END '){$findings.Add(@{file=$Label;kind='private-key-or-personal-certificate'})}
  foreach($kind in $context.Keys){
    foreach($value in $context[$kind]){
      if($value -isnot [string] -or $value.Length -lt 8 -or $value.Length -gt 1024){continue}
      if($utf8.Contains($value) -or $wide.Contains($value)){$findings.Add(@{file=$Label;kind=$kind});break}
    }
  }
}
function Check-Content([string]$Label,[byte[]]$Data){
  # Bounded decoding windows avoid holding multiple full binary-sized strings.
  for($offset=0;$offset -lt $Data.Length;$offset+=1015808){
    $size=[Math]::Min(1048576,$Data.Length-$offset)
    $window=[byte[]]::new($size)
    [Buffer]::BlockCopy($Data,$offset,$window,0,$size)
    Check-Window $Label $window
  }
}
function Check-Name([string]$Label){
  if($Label -match '(?i)\.(wallet|sqlite3?|db)(?:-(?:wal|shm|journal))?$|\.(token|pem|key|crt|cer|der|p8|p12|pfx|jks|keystore|mobileprovision)$|(?:^|/)(?:\.env(?:\.[^/]*)?|pairing\.json|sessions\.json|wifi\.json|service\.json|connection\.json)$'){$findings.Add(@{file=$Label;kind='private-runtime-file'})}
}
if($SelfTest){
  Check-Content 'synthetic-path' ([Text.Encoding]::UTF8.GetBytes(('C:'+'/Us'+'ers/'+'fixture/private')))
  Check-Content 'synthetic-wide' ([Text.Encoding]::Unicode.GetBytes(('C:'+'/Us'+'ers/'+'fixture/private')))
  Check-Name 'folder/secret.WALLET'
  Check-Name 'folder/chain.sqlite-wal'
  if($findings.Count -ne 4){throw 'Privacy scanner self-test failed'}
  Write-Output '{"selfTest":true,"cases":4,"matchedValuesPrinted":false}'
  exit 0
}
if(-not $ArtifactPath){throw 'Supply -ArtifactPath FILE-or-DIRECTORY'}
$target=Get-Item -LiteralPath $ArtifactPath
if($target.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'Artifact symlink/reparse point rejected'}
$files=0;$total=0L
if($target.PSIsContainer){
  throw 'Use node tools/artifact-privacy.mjs DIRECTORY for bounded portable-folder scans'
}else{
  if($target.Length -gt 268435456){throw 'Archive scan size exceeded'}
  $archive=[IO.Compression.ZipFile]::OpenRead($target.FullName)
  try{
    foreach($entry in $archive.Entries){
      $label=$entry.FullName
      if($label.EndsWith('/')){continue}
      if($label.StartsWith('/') -or $label.Contains('\') -or $label.Split('/') -contains '..' -or $label -match '^[A-Za-z]:'){throw 'Unsafe archive path'}
      if(++$files -gt 20000 -or $entry.Length -gt 67108864 -or ($total+$entry.Length) -gt 536870912){throw 'Archive scan bounds exceeded'}
      $total+=$entry.Length;Check-Name $label
      $inputStream=$entry.Open();$buffer=[byte[]]::new(65536);$outputStream=[IO.MemoryStream]::new()
      try{
        while(($count=$inputStream.Read($buffer,0,$buffer.Length)) -gt 0){
          if(($outputStream.Length+$count) -gt $entry.Length){throw 'Archive entry exceeded declared size'}
          $outputStream.Write($buffer,0,$count)
        }
        if($outputStream.Length -ne $entry.Length){throw 'Truncated archive entry'}
        Check-Content $label ($outputStream.ToArray())
      }finally{$inputStream.Dispose();$outputStream.Dispose()}
    }
  }finally{$archive.Dispose()}
}
@{artifact=$target.Name;files=$files;decodedBytes=$total;findings=@($findings.ToArray());limitations='Bounded Windows string/filename scan; not an independent secret detector or complete privacy proof'} | ConvertTo-Json -Depth 5
if($findings.Count){exit 1}
