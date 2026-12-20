param(
    [Parameter(Mandatory)][string]$Windres
)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName WindowsBase,PresentationCore
[Threading.Thread]::CurrentThread.CurrentCulture = [Globalization.CultureInfo]::InvariantCulture
$repo = Split-Path -Parent $PSScriptRoot
$desktop = Join-Path $repo 'wallet-ui/desktop/assets'
$android = Join-Path $repo 'wallet-ui/android/src/main/res/drawable'
$ios = Join-Path $repo 'clients/ios/App/Assets.xcassets/AppIcon.appiconset'
$compiler = (Resolve-Path -LiteralPath $Windres).Path
$font = [Windows.Media.GlyphTypeface]::new([uri](Join-Path $repo 'wallet-ui/assets/Phosphor-Fill.ttf'))
[xml]$mountain = Get-Content -LiteralPath (Join-Path $repo 'branding/mountain.svg') -Raw
$newline = [string][char]10

# The badges use the same official Phosphor Fill glyphs as the in-app controls.
$badges = [ordered]@{ wallet = 0xe68a; node = 0xedde; miner = 0xe610 }

function Paint([string]$Color) {
    [Windows.Media.SolidColorBrush]::new([Windows.Media.ColorConverter]::ConvertFromString($Color))
}

function Get-BadgeGeometry([int]$Code, [double]$Extent, [double]$CenterX, [double]$CenterY) {
    $index = $font.CharacterToGlyphMap[$Code]
    if (!$index) { throw 'The Phosphor badge glyph is missing' }
    $geometry = $font.GetGlyphOutline($index, $Extent, $Extent).Clone()
    $bounds = $geometry.Bounds
    $geometry.Transform = [Windows.Media.TranslateTransform]::new(
        $CenterX - $bounds.Left - $bounds.Width / 2,
        $CenterY - $bounds.Top - $bounds.Height / 2)
    $geometry
}

function Render-Icon([int]$Code, [int]$Size, [bool]$Opaque) {
    $visual = [Windows.Media.DrawingVisual]::new()
    $drawing = $visual.RenderOpen()
    try {
        $drawing.PushTransform([Windows.Media.ScaleTransform]::new($Size / 256.0, $Size / 256.0))
        $rounding = if ($Opaque) { 0 } else { 50 }
        $drawing.DrawRoundedRectangle((Paint '#F4FAFF'), $null,
            [Windows.Rect]::new(0, 0, 256, 256), $rounding, $rounding)
        $drawing.PushTransform([Windows.Media.TranslateTransform]::new(13, 94))
        $drawing.PushTransform([Windows.Media.ScaleTransform]::new(2.3, 2.3))
        foreach ($path in $mountain.svg.path) {
            $drawing.DrawGeometry((Paint $path.fill), $null, [Windows.Media.Geometry]::Parse($path.d))
        }
        $drawing.Pop()
        $drawing.Pop()
        $drawing.DrawRoundedRectangle((Paint '#164385'), $null,
            [Windows.Rect]::new(22, 23, 92, 92), 25, 25)
        $drawing.DrawGeometry((Paint '#FFFFFF'), $null, (Get-BadgeGeometry $Code 68 68 69))
        $drawing.Pop()
    } finally { $drawing.Close() }

    $bitmap = [Windows.Media.Imaging.RenderTargetBitmap]::new(
        $Size, $Size, 96, 96, [Windows.Media.PixelFormats]::Pbgra32)
    $bitmap.Render($visual)
    $encoding = [Windows.Media.Imaging.PngBitmapEncoder]::new()
    if ($Opaque) {
        $bitmap = [Windows.Media.Imaging.FormatConvertedBitmap]::new(
            $bitmap, [Windows.Media.PixelFormats]::Rgb24, $null, 0)
    }
    $encoding.Frames.Add([Windows.Media.Imaging.BitmapFrame]::Create($bitmap))
    $buffer = [IO.MemoryStream]::new()
    try { $encoding.Save($buffer); ,$buffer.ToArray() }
    finally { $buffer.Dispose() }
}

function Write-Icon([string]$Name, [int]$Code) {
    $sizes = 16, 20, 24, 32, 40, 48, 64, 96, 128, 256
    $frames = foreach ($size in $sizes) {
        [pscustomobject]@{ Size = $size; Bytes = (Render-Icon $Code $size $false) }
    }
    $ico = Join-Path $desktop "cairn-$Name.ico"
    $stream = [IO.File]::Create($ico)
    $file = [IO.BinaryWriter]::new($stream)
    try {
        $file.Write([uint16]0)
        $file.Write([uint16]1)
        $file.Write([uint16]$frames.Count)
        $offset = 6 + $frames.Count * 16
        foreach ($frame in $frames) {
            $edge = [byte]($frame.Size % 256)
            $file.Write($edge)
            $file.Write($edge)
            $file.Write([uint16]0)
            $file.Write([uint16]1)
            $file.Write([uint16]32)
            $file.Write([uint32]$frame.Bytes.Length)
            $file.Write([uint32]$offset)
            $offset += $frame.Bytes.Length
        }
        foreach ($frame in $frames) { $file.Write([byte[]]$frame.Bytes) }
    } finally { $file.Dispose() }

    [IO.File]::WriteAllBytes((Join-Path $desktop "cairn-$Name.png"), $frames[-1].Bytes)
    Push-Location -LiteralPath $desktop
    try {
        $rc = "cairn-$Name.rc"
        [IO.File]::WriteAllText((Join-Path $desktop $rc), ('1 ICON "cairn-' + $Name + '.ico"' + $newline), [Text.Encoding]::ASCII)
        & $compiler -J rc -O res -i $rc -o "cairn-$Name.res"
        if ($LASTEXITCODE) { throw "Unable to compile the $Name Windows icon" }
    } finally { Pop-Location }
}

foreach ($entry in $badges.GetEnumerator()) { Write-Icon $entry.Key $entry.Value }
[IO.File]::WriteAllBytes((Join-Path $ios 'Cairn.png'), (Render-Icon $badges.wallet 1024 $true))

# Keep the adaptive foreground and its monochrome variant within the launcher mask.
$wallet = Get-BadgeGeometry $badges.wallet 15 41 37
$translation = $wallet.Transform
$wallet.Transform = [Windows.Media.Transform]::Identity
$glyph = $wallet.ToString([Globalization.CultureInfo]::InvariantCulture).Trim()
$fill = 'evenOdd'
if ($glyph.StartsWith('F1')) { $fill = 'nonZero'; $glyph = $glyph.Substring(2).Trim() }
elseif ($glyph.StartsWith('F0')) { $glyph = $glyph.Substring(2).Trim() }
$glyph = [regex]::Replace($glyph, '-?\d+\.\d{5,}', {
    param($match)
    ([double]$match.Value).ToString('0.####', [Globalization.CultureInfo]::InvariantCulture)
})
$badgePath = 'M36,27 H46 Q51,27 51,32 V42 Q51,47 46,47 H36 Q31,47 31,42 V32 Q31,27 36,27 Z'
foreach ($mono in $false, $true) {
    $paths = foreach ($path in $mountain.svg.path) {
        if (!$mono -or $path.fill -eq '#164385') {
            "        <path android:fillColor=""$($path.fill)"" android:pathData=""$($path.d)""/>"
        }
    }
    $glyphColor = if ($mono) { '#164385' } else { '#FFFFFF' }
    $tile = if (!$mono) {
        "    <path android:fillColor=""#164385"" android:pathData=""$badgePath""/>"
    }
    $source = @"
<?xml version="1.0" encoding="utf-8"?>
<!-- Generated by tools/build-app-icons.ps1 from the Cairn mark and Phosphor Fill. -->
<vector xmlns:android="http://schemas.android.com/apk/res/android" android:width="108dp" android:height="108dp"
    android:viewportWidth="108" android:viewportHeight="108">
    <group android:translateX="24" android:translateY="41" android:scaleX="0.60" android:scaleY="0.60">
$($paths -join $newline)
    </group>
$tile
    <group android:translateX="$($translation.X)" android:translateY="$($translation.Y)">
        <path android:fillColor="$glyphColor" android:fillType="$fill" android:pathData="$glyph"/>
    </group>
</vector>
"@
    $name = if ($mono) { 'cairn_wallet_monochrome.xml' } else { 'cairn_mountain_foreground.xml' }
    [IO.File]::WriteAllText((Join-Path $android $name), $source + $newline)
}
