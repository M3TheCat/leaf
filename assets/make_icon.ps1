param([string]$Out)
# Renders the leaf glyph (U+1F343) in Leaf green into leaf.ico + leaf.rgba (64x64 RGBA)
Add-Type -AssemblyName System.Drawing
New-Item -ItemType Directory -Force $Out | Out-Null
$glyph = [char]::ConvertFromUtf32(0x1F343)
$green = [System.Drawing.Color]::FromArgb(255, 63, 166, 107)

function Render([int]$size) {
    $bmp = New-Object System.Drawing.Bitmap $size, $size, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.Clear([System.Drawing.Color]::Transparent)
    $g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
    $g.SmoothingMode = 'AntiAlias'
    # draw large, then measure the real ink box and scale it to fill the icon
    $big = 512
    $tmp = New-Object System.Drawing.Bitmap $big, $big, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $tg = [System.Drawing.Graphics]::FromImage($tmp)
    $tg.Clear([System.Drawing.Color]::Transparent)
    $tg.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAlias
    $font = New-Object System.Drawing.Font 'Segoe UI Symbol', 300, ([System.Drawing.GraphicsUnit]::Pixel)
    $tg.DrawString($glyph, $font, (New-Object System.Drawing.SolidBrush $green), 0, 0)
    $minX = $big; $minY = $big; $maxX = 0; $maxY = 0
    for ($y = 0; $y -lt $big; $y += 2) { for ($x = 0; $x -lt $big; $x += 2) {
        if ($tmp.GetPixel($x, $y).A -gt 20) { if ($x -lt $minX) { $minX = $x }; if ($y -lt $minY) { $minY = $y }; if ($x -gt $maxX) { $maxX = $x }; if ($y -gt $maxY) { $maxY = $y } }
    } }
    $w = $maxX - $minX + 2; $h = $maxY - $minY + 2
    $s = [Math]::Max($w, $h)
    $pad = [int]($size * 0.04)
    $dst = $size - 2 * $pad
    $dw = $dst * $w / $s; $dh = $dst * $h / $s
    $g.InterpolationMode = 'HighQualityBicubic'
    $rect = New-Object System.Drawing.RectangleF (($size - $dw) / 2), (($size - $dh) / 2), $dw, $dh
    $g.DrawImage($tmp, $rect, (New-Object System.Drawing.RectangleF $minX, $minY, $w, $h), [System.Drawing.GraphicsUnit]::Pixel)
    $g.Dispose(); $tg.Dispose(); $tmp.Dispose()
    return $bmp
}

# ICO with PNG entries
$sizes = 16, 24, 32, 48, 64, 128, 256
$pngs = @()
foreach ($s in $sizes) {
    $b = Render $s
    $ms = New-Object System.IO.MemoryStream
    $b.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $pngs += , $ms.ToArray()
    if ($s -eq 256) { $b.Save((Join-Path $Out 'leaf.png'), [System.Drawing.Imaging.ImageFormat]::Png) }
    if ($s -eq 64) {
        $raw = New-Object byte[] (64 * 64 * 4)
        for ($y = 0; $y -lt 64; $y++) { for ($x = 0; $x -lt 64; $x++) {
            $c = $b.GetPixel($x, $y); $i = ($y * 64 + $x) * 4
            $raw[$i] = $c.R; $raw[$i + 1] = $c.G; $raw[$i + 2] = $c.B; $raw[$i + 3] = $c.A
        } }
        [IO.File]::WriteAllBytes((Join-Path $Out 'leaf.rgba'), $raw)
    }
    $b.Dispose()
}
$fs = New-Object System.IO.MemoryStream
$bw = New-Object System.IO.BinaryWriter $fs
$bw.Write([uint16]0); $bw.Write([uint16]1); $bw.Write([uint16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $s = $sizes[$i]; $d = if ($s -ge 256) { 0 } else { $s }
    $bw.Write([byte]$d); $bw.Write([byte]$d); $bw.Write([byte]0); $bw.Write([byte]0)
    $bw.Write([uint16]1); $bw.Write([uint16]32)
    $bw.Write([uint32]$pngs[$i].Length); $bw.Write([uint32]$offset)
    $offset += $pngs[$i].Length
}
foreach ($p in $pngs) { $bw.Write($p) }
[IO.File]::WriteAllBytes((Join-Path $Out 'leaf.ico'), $fs.ToArray())
"ok"
