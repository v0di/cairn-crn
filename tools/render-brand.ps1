$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing.Common
$root = Split-Path -Parent $PSScriptRoot
[xml]$art = Get-Content -LiteralPath (Join-Path $root 'branding/mountain.svg') -Raw
$paths = @($art.svg.path)
$plum = '#321B38'
$ivory = '#F7F0E7'

function Read-Shape([string]$data) {
    $words = $data.Split(' ', [StringSplitOptions]::RemoveEmptyEntries)
    $shape = [Drawing.Drawing2D.GraphicsPath]::new()
    $point = [Drawing.PointF]::Empty
    for ($index = 0; $index -lt $words.Length;) {
        switch -CaseSensitive ($words[$index++]) {
            'M' { $point = [Drawing.PointF]::new([single]$words[$index++], [single]$words[$index++]) }
            'L' {
                $end = [Drawing.PointF]::new([single]$words[$index++], [single]$words[$index++])
                $shape.AddLine($point, $end)
                $point = $end
            }
            'C' {
                $first = [Drawing.PointF]::new([single]$words[$index++], [single]$words[$index++])
                $second = [Drawing.PointF]::new([single]$words[$index++], [single]$words[$index++])
                $end = [Drawing.PointF]::new([single]$words[$index++], [single]$words[$index++])
                $shape.AddBezier($point, $first, $second, $end)
                $point = $end
            }
            'Z' { $shape.CloseFigure() }
            default { $shape.Dispose(); throw 'Unsupported logo path command' }
        }
    }
    return $shape
}

function Render([int]$width, [int]$height, [bool]$tile, [string]$ink) {
    $format = if ($tile) { [Drawing.Imaging.PixelFormat]::Format24bppRgb } else { [Drawing.Imaging.PixelFormat]::Format32bppArgb }
    $bitmap = [Drawing.Bitmap]::new($width, $height, $format)
    $g = [Drawing.Graphics]::FromImage($bitmap)
    try {
        $g.Clear($(if ($tile) { [Drawing.ColorTranslator]::FromHtml($ivory) } else { [Drawing.Color]::Transparent }))
        $g.SmoothingMode = [Drawing.Drawing2D.SmoothingMode]::AntiAlias
        $factor = [single]($width * $(if ($tile) { 0.73 } else { 0.94 }) / 100)
        $g.TranslateTransform(($width - 100 * $factor) / 2, ($height - 56 * $factor) / 2)
        $g.ScaleTransform($factor, $factor)
        for ($index = 0; $index -lt $paths.Count; $index++) {
            $shape = Read-Shape $paths[$index].d
            $brush = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml($(if ($index -eq 0) { $ink } else { $paths[$index].fill })))
            try { $g.FillPath($brush, $shape) } finally { $shape.Dispose(); $brush.Dispose() }
        }
    } finally { $g.Dispose() }
    return $bitmap
}

function Save-Png([string]$name, [int]$width, [int]$height, [bool]$tile, [string]$ink) {
    $bitmap = Render $width $height $tile $ink
    try { $bitmap.Save((Join-Path $root $name), [Drawing.Imaging.ImageFormat]::Png) } finally { $bitmap.Dispose() }
}

function Save-Rgba([string]$name, [int]$width, [int]$height, [bool]$tile, [string]$ink) {
    $bitmap = Render $width $height $tile $ink
    try {
        $bytes = [byte[]]::new($width * $height * 4)
        $index = 0
        for ($y = 0; $y -lt $height; $y++) {
            for ($x = 0; $x -lt $width; $x++) {
                $pixel = $bitmap.GetPixel($x, $y)
                $bytes[$index++] = $pixel.R
                $bytes[$index++] = $pixel.G
                $bytes[$index++] = $pixel.B
                $bytes[$index++] = $pixel.A
            }
        }
        [IO.File]::WriteAllBytes((Join-Path $root $name), $bytes)
    } finally { $bitmap.Dispose() }
}

Save-Rgba 'desktop/assets/cairn-mountain.rgba' 160 90 $false $plum
Save-Rgba 'desktop/assets/cairn-mountain-night.rgba' 160 90 $false $ivory
Save-Rgba 'desktop/assets/cairn-window.rgba' 64 64 $true $plum
Save-Png 'mobile/ios/Cairn/Assets.xcassets/CairnMark.imageset/CairnMark.png' 320 180 $false $plum
Save-Png 'mobile/ios/Cairn/Assets.xcassets/CairnMark.imageset/CairnMarkNight.png' 320 180 $false $ivory
Save-Png 'mobile/ios/Cairn/Assets.xcassets/AppIcon.appiconset/AppIcon-512@2x.png' 1024 1024 $true $plum

$android = Join-Path $root 'mobile/android/app/src/main/res/drawable'
foreach ($item in @(@('cairn_mark', $plum), @('cairn_mark_night', $ivory), @('cairn_icon', $plum))) {
    $tile = $item[0] -ceq 'cairn_icon'
    $vector = if ($tile) {
        '<vector xmlns:android="http://schemas.android.com/apk/res/android" android:width="108dp" android:height="108dp" android:viewportWidth="100" android:viewportHeight="100">' +
        '<path android:fillColor="#F7F0E7" android:pathData="M0,0H100V100H0Z"/>' +
        '<group android:scaleX="0.73" android:scaleY="0.73" android:translateX="13.5" android:translateY="29.56">'
    } else {
        '<vector xmlns:android="http://schemas.android.com/apk/res/android" android:width="60dp" android:height="34dp" android:viewportWidth="100" android:viewportHeight="56">'
    }
    $vector += '<path android:fillColor="' + $item[1] + '" android:pathData="' + $paths[0].d + '"/>'
    $vector += '<path android:fillColor="' + $paths[1].fill + '" android:pathData="' + $paths[1].d + '"/>'
    if ($tile) { $vector += '</group>' }
    [IO.File]::WriteAllText((Join-Path $android ($item[0] + '.xml')), $vector + "</vector>" + [Environment]::NewLine)
}
