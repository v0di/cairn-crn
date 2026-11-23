param([string]$Windres = 'windres')

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing.Common
$assetDir = Join-Path $PSScriptRoot 'assets'
New-Item -Path $assetDir -ItemType Directory -Force | Out-Null
$logo = [Drawing.Bitmap]::new((Resolve-Path (Join-Path $PSScriptRoot '../assets/cairn-mark.png')).Path)
$sizes = 16, 32, 48, 256
$images = [Collections.Generic.List[byte[]]]::new()
try {
    foreach ($size in $sizes) {
        $tile = [Drawing.Bitmap]::new($size, $size, [Drawing.Imaging.PixelFormat]::Format32bppArgb)
        $canvas = [Drawing.Graphics]::FromImage($tile)
        $buffer = [IO.MemoryStream]::new()
        try {
            $canvas.Clear([Drawing.ColorTranslator]::FromHtml('#E9EDF4'))
            $canvas.InterpolationMode = [Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
            $width = [int]($size * .75)
            $height = [int]($width * $logo.Height / $logo.Width)
            $canvas.DrawImage($logo, [Drawing.Rectangle]::new(
                [int](($size - $width) / 2), [int](($size - $height) / 2), $width, $height))
            $tile.Save($buffer,[Drawing.Imaging.ImageFormat]::Png)
            $images.Add($buffer.ToArray())
        } finally {
            $canvas.Dispose()
            $tile.Dispose()
            $buffer.Dispose()
        }
    }
} finally {
    $logo.Dispose()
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
