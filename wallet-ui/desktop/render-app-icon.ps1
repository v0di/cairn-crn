param([string]$Windres = 'windres')

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing.Common
$assetDir = Join-Path $PSScriptRoot 'assets'
New-Item -Path $assetDir -ItemType Directory -Force | Out-Null
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
[xml]$art = Get-Content -LiteralPath (Join-Path $root 'branding/mountain.svg') -Raw
if ($art.svg.viewBox -ne '0 0 100 56') { throw 'Unexpected mountain viewport' }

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
    $shape
}

function New-Tile([int]$pixels) {
    $bitmap = [Drawing.Bitmap]::new($pixels, $pixels, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $canvas = [Drawing.Graphics]::FromImage($bitmap)
    $frame = [Drawing.Drawing2D.GraphicsPath]::new()
    $paper = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml('#E9EDF4'))
    try {
        $canvas.Clear([Drawing.Color]::Transparent)
        $canvas.SmoothingMode = [Drawing.Drawing2D.SmoothingMode]::AntiAlias
        $inset = [single]($pixels * .055)
        $diameter = [single]($pixels * .30)
        $far = [single]($pixels - $inset - $diameter)
        $frame.AddArc($inset, $inset, $diameter, $diameter, 180, 90)
        $frame.AddArc($far, $inset, $diameter, $diameter, 270, 90)
        $frame.AddArc($far, $far, $diameter, $diameter, 0, 90)
        $frame.AddArc($inset, $far, $diameter, $diameter, 90, 90)
        $frame.CloseFigure()
        $canvas.FillPath($paper, $frame)
        $scale = [single]($pixels * .0073)
        # The mountain's visible bounds are centered at (50, 27.5).
        $canvas.TranslateTransform($pixels / 2 - 50 * $scale, $pixels / 2 - 27.5 * $scale)
        $canvas.ScaleTransform($scale, $scale)
        foreach ($path in $art.svg.path) {
            $shape = Read-Shape $path.d
            $ink = [Drawing.SolidBrush]::new([Drawing.ColorTranslator]::FromHtml($path.fill))
            try { $canvas.FillPath($ink, $shape) } finally { $ink.Dispose(); $shape.Dispose() }
        }
    } catch {
        $bitmap.Dispose()
        throw
    } finally {
        $paper.Dispose()
        $frame.Dispose()
        $canvas.Dispose()
    }
    $bitmap
}

$sizes = 16, 20, 24, 32, 40, 48, 64, 96, 128, 256
$images = [Collections.Generic.List[byte[]]]::new()
foreach ($size in $sizes) {
    $large = New-Tile ($size * 4)
    $tile = [Drawing.Bitmap]::new($size, $size, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $canvas = [Drawing.Graphics]::FromImage($tile)
    $buffer = [IO.MemoryStream]::new()
    try {
        $canvas.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
        $canvas.PixelOffsetMode = [Drawing.Drawing2D.PixelOffsetMode]::Half
        $canvas.DrawImage($large, [Drawing.Rectangle]::new(0, 0, $size, $size))
        $tile.Save($buffer, [Drawing.Imaging.ImageFormat]::Png)
        $images.Add($buffer.ToArray())
    } finally {
        $canvas.Dispose()
        $large.Dispose()
        $tile.Dispose()
        $buffer.Dispose()
    }
}
[IO.File]::WriteAllBytes((Join-Path $assetDir 'cairn-app.png'), $images[$images.Count - 1])
$file = [IO.BinaryWriter]::new([IO.File]::Create((Join-Path $assetDir 'cairn-app.ico')))
try {
    $file.Write([uint16]0)
    $file.Write([uint16]1)
    $file.Write([uint16]$sizes.Count)
    $offset = 6 + 16 * $sizes.Count
    for ($i=0; $i -lt $sizes.Count; $i++) {
        $width = [byte]($sizes[$i] % 256)
        $file.Write($width)
        $file.Write($width)
        $file.Write([uint16]0)
        $file.Write([uint16]1)
        $file.Write([uint16]32)
        $file.Write([uint32]$images[$i].Length)
        $file.Write([uint32]$offset)
        $offset += $images[$i].Length
    }
    foreach ($image in $images) { $file.Write($image) }
} finally {
    $file.Dispose()
}
Push-Location $assetDir
try {
    & $Windres -J rc -O res -i cairn-app.rc -o cairn-app.res
    if ($LASTEXITCODE) { throw 'Could not compile the Windows icon resource' }
} finally {
    Pop-Location
}
