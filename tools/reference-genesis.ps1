param(
    [Parameter(Mandatory)][string]$ReferenceRunner,
    [ValidateSet('mainnet','testnet','regtest')][string]$Profile = 'regtest',
    [uint64]$Nonce
)
$ErrorActionPreference = 'Stop'

function Write-BigEndian([IO.Stream]$Stream, [uint64]$Value, [int]$Width) {
    for ($index = $Width - 1; $index -ge 0; --$index) {
        $Stream.WriteByte([byte](($Value -shr ($index * 8)) -band 255))
    }
}

function Get-Commitment([byte]$Domain, [byte[][]]$Fields) {
    $stream = [IO.MemoryStream]::new()
    try {
        $stream.Write([Text.Encoding]::ASCII.GetBytes('CAIRN/PQ/1'))
        $stream.WriteByte($Domain)
        foreach ($field in $Fields) {
            Write-BigEndian $stream $field.Length 8
            $stream.Write($field)
        }
        return ,([Security.Cryptography.SHA3_512]::HashData($stream.ToArray()))
    } finally { $stream.Dispose() }
}

function Get-Hex([byte[]]$Value) { [Convert]::ToHexStringLower($Value) }

$config = switch ($Profile) {
    'mainnet' { @{ number=1; bits=501; time=1796313600; selected=3261 } }
    'testnet' { @{ number=2; bits=505; time=1796313600; selected=44 } }
    'regtest' { @{ number=3; bits=511; time=1794614400; selected=1 } }
}
$network = [byte[]](0x50,0x51,0,$config.number)
$version = [byte[]](0,1)
$height = [byte[]]::new(4)
$parent = [byte[]]::new(64)
$empty = Get-Commitment 4 @()
$root = Get-Commitment 7 @($height, $empty)
$target = [byte[]]::new(64)
[Array]::Fill[byte]($target, 255)
$padding = [int][Math]::Floor((512 - $config.bits) / 8.0)
for ($index=0; $index -lt $padding; ++$index) { $target[$index] = 0 }
$remainder = $config.bits % 8
if ($remainder -ne 0) { $target[$padding] = [byte]((1 -shl $remainder) - 1) }
$targetHex = Get-Hex $target
$saltHash = Get-Commitment 10 @($network, $version, $parent, $height)
$salt = Get-Hex $saltHash[0..31]

$claimed = if ($PSBoundParameters.ContainsKey('Nonce')) { $Nonce } else { [uint64]$config.selected }
foreach ($nonce in @($claimed)) {
    $stream = [IO.MemoryStream]::new()
    try {
        foreach ($field in @($version, $network, $height, $parent, $root)) { $stream.Write($field) }
        Write-BigEndian $stream $config.time 8
        $stream.Write($target)
        Write-BigEndian $stream $nonce 8
        $header = $stream.ToArray()
    } finally { $stream.Dispose() }
    $challenge = Get-Hex (Get-Commitment 9 @(,$header))
    $tag = & $ReferenceRunner $challenge $salt
    if ($LASTEXITCODE -ne 0 -or $tag -cnotmatch '^[a-f0-9]{128}$') { throw 'Argon2 reference failed' }
    if ([string]::CompareOrdinal($tag, $targetHex) -le 0) {
        [ordered]@{ nonce=$nonce; header=(Get-Hex $header); root=(Get-Hex $root);
            challenge=$challenge; salt=$salt; tag=$tag;
            id=(Get-Hex (Get-Commitment 8 @(,$header))) } | ConvertTo-Json
        exit 0
    }
}
throw 'The specified genesis nonce does not meet the selected profile target'
