param([Parameter(Mandatory)][string]$BinDirectory)

$ErrorActionPreference = 'Stop'
$assets = Join-Path (Split-Path -Parent $PSScriptRoot) 'wallet-ui/desktop/assets'
$binaries = (Resolve-Path -LiteralPath $BinDirectory).Path
$dimensions = 16, 20, 24, 32, 40, 48, 64, 96, 128, 256
if (!('Cairn.Tests.IconBytes' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
namespace Cairn.Tests {
    public static class IconBytes {
        public static bool Contains(byte[] section, byte[] frame) {
            return section.AsSpan().IndexOf(frame) >= 0;
        }
    }
}
'@
}

function Read-ResourceSection([string]$Binary) {
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($Binary))
    try {
        $stream = $reader.BaseStream
        if ($reader.ReadUInt16() -ne 0x5a4d) { throw 'Expected a Windows executable' }
        $stream.Position = 0x3c
        $header = [long]$reader.ReadUInt32()
        $stream.Position = $header
        if ($reader.ReadUInt32() -ne 0x4550) { throw 'Invalid executable header' }
        $stream.Position = $header + 6
        $count = $reader.ReadUInt16()
        $stream.Position = $header + 20
        $sectionTable = $header + 24 + $reader.ReadUInt16()
        for ($i = 0; $i -lt $count; $i++) {
            $offset = $sectionTable + 40 * $i
            $stream.Position = $offset
            $name = [Text.Encoding]::ASCII.GetString($reader.ReadBytes(8)).TrimEnd([char]0)
            if ($name -ne '.rsrc') { continue }
            $stream.Position = $offset + 16
            $length = $reader.ReadUInt32()
            $start = $reader.ReadUInt32()
            if ($length -gt 2MB -or [long]$start + $length -gt $stream.Length) {
                throw 'Invalid resource section range'
            }
            $stream.Position = $start
            return ,$reader.ReadBytes([int]$length)
        }
        throw "No Windows resource section in $Binary"
    } finally { $reader.Dispose() }
}

$identities = foreach ($app in 'wallet','node','miner') {
    $section = Read-ResourceSection (Join-Path $binaries "cairn-$app-desktop.exe")
    $file = [IO.BinaryReader]::new([IO.File]::OpenRead((Join-Path $assets "cairn-$app.ico")))
    try {
        if ($file.ReadUInt16() -ne 0 -or $file.ReadUInt16() -ne 1 -or $file.ReadUInt16() -ne $dimensions.Count) {
            throw "Unexpected icon frame count for Cairn $app"
        }
        for ($i = 0; $i -lt $dimensions.Count; $i++) {
            $file.BaseStream.Position = 6 + 16 * $i
            $encoded = [byte]($dimensions[$i] % 256)
            if ($file.ReadByte() -ne $encoded -or $file.ReadByte() -ne $encoded) {
                throw "Unexpected icon extent for Cairn $app"
            }
            $file.BaseStream.Position += 6
            $length = $file.ReadUInt32()
            $file.BaseStream.Position = $file.ReadUInt32()
            if ($length -gt 1MB -or $file.BaseStream.Position + $length -gt $file.BaseStream.Length) {
                throw "Invalid icon range for Cairn $app"
            }
            if (![Cairn.Tests.IconBytes]::Contains($section, $file.ReadBytes([int]$length))) {
                throw "Cairn $app is missing its $($dimensions[$i])-pixel launcher badge"
            }
        }
    } finally { $file.Dispose() }
    (Get-FileHash -LiteralPath (Join-Path $assets "cairn-$app.ico")).Hash
}
if (@($identities | Sort-Object -Unique).Count -ne 3) { throw 'The apps share a launcher badge' }
'Verified 10 native icon sizes for each of Wallet, Node, and Miner.'
