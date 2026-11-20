param([Parameter(Mandatory)][string]$Path)
$ErrorActionPreference = 'Stop'
$files = @(Get-ChildItem -LiteralPath $Path -File -Recurse)
if (!$files.Count) { throw 'Privacy scan requires an existing artifact with files' }
foreach ($file in $files) {
    if ($file.Length -gt 128MB -or $file.Extension -match '^\.(wallet|redb|db|sqlite|token|pem|key|p12|keystore|js|mjs|cjs)$') {
        throw "Unexpected file in package: $($file.Name)"
    }
    $raw = [IO.File]::ReadAllBytes($file.FullName)
    $latin = [Text.Encoding]::Latin1.GetString($raw)
    $utf16 = [Text.Encoding]::Unicode.GetString($raw)
    foreach ($text in @($latin,$utf16)) {
        $operatorPath = '(?i)(?:[a-z]:[\\/](?:users|documents and settings)[\\/][^\\\s/]+|/(?:Users|home)/[^/\s]+/)'
        $secret = '(?i)-----BEGIN (?:[A-Z ]*PRIVATE KEY|CERTIFICATE)-----\s+[A-Za-z0-9+/=\r\n]{32,}|gh[pousr]_[A-Za-z0-9]{30,}|AKIA[0-9A-Z]{16}'
        if ($text -match $operatorPath -or $text -match $secret) {
            throw "Artifact contains a machine path or secret-like data: $($file.Name)"
        }
    }
}
[ordered]@{files=$files.Count;findings=0} | ConvertTo-Json -Compress
