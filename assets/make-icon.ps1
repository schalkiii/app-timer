# Draws the app icon (blue rounded square + white clock + dark stop badge)
# and writes assets/icon.ico (16-256 px, PNG-compressed entries) plus assets/icon.png (256 px preview).
# Usage: pwsh -NoProfile -File assets/make-icon.ps1
Add-Type -AssemblyName System.Drawing
$ErrorActionPreference = 'Stop'

$outDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$design = 1024.0

function New-RoundRect([float]$x, [float]$y, [float]$w, [float]$h, [float]$r) {
    $p = [System.Drawing.Drawing2D.GraphicsPath]::new()
    $d = [float]($r * 2)
    $p.AddArc($x, $y, $d, $d, [float]180, [float]90)
    $p.AddArc($x + $w - $d, $y, $d, $d, [float]270, [float]90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, [float]0, [float]90)
    $p.AddArc($x, $y + $h - $d, $d, $d, [float]90, [float]90)
    $p.CloseFigure()
    return $p
}

function New-RoundPen([string]$hex, [float]$w) {
    $pen = [System.Drawing.Pen]::new([System.Drawing.ColorTranslator]::FromHtml($hex), $w)
    $pen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
    $pen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round
    $pen.LineJoin = [System.Drawing.Drawing2D.LineJoin]::Round
    return $pen
}

function New-IconBitmap([int]$size) {
    $bmp = [System.Drawing.Bitmap]::new($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)
    $s = [float]($size / $design)

    # Background: blue gradient rounded square
    $bg = New-RoundRect ([float](40 * $s)) ([float](40 * $s)) ([float](944 * $s)) ([float](944 * $s)) ([float](220 * $s))
    $brush = [System.Drawing.Drawing2D.LinearGradientBrush]::new(
        [System.Drawing.PointF]::new([float](90 * $s), [float](60 * $s)),
        [System.Drawing.PointF]::new([float](930 * $s), [float](960 * $s)),
        [System.Drawing.ColorTranslator]::FromHtml('#6AA9FF'),
        [System.Drawing.ColorTranslator]::FromHtml('#2352D6'))
    $g.FillPath($brush, $bg)

    # Clock ring
    $white = [System.Drawing.Color]::White
    $cx = [float](470 * $s); $cy = [float](450 * $s)
    $ringR = [float](222 * $s); $ringW = [float](86 * $s)
    $ringPen = New-RoundPen '#FFFFFF' $ringW
    $g.DrawEllipse($ringPen, [float]($cx - $ringR), [float]($cy - $ringR), [float]($ringR * 2), [float]($ringR * 2))

    # Clock hands (12 o'clock and 3 o'clock)
    $handPen = New-RoundPen '#FFFFFF' ([float](74 * $s))
    $g.DrawLine($handPen, $cx, $cy, $cx, [float](294 * $s))
    $g.DrawLine($handPen, $cx, $cy, [float](604 * $s), $cy)

    # Center hub
    $hubR = [float](48 * $s)
    $g.FillEllipse([System.Drawing.SolidBrush]::new($white), [float]($cx - $hubR), [float]($cy - $hubR), [float]($hubR * 2), [float]($hubR * 2))

    # Badge: white rim, navy disc, white X
    $bx = [float](748 * $s); $by = [float](748 * $s)
    $rimR = [float](214 * $s); $discR = [float](176 * $s)
    $g.FillEllipse([System.Drawing.SolidBrush]::new($white), [float]($bx - $rimR), [float]($by - $rimR), [float]($rimR * 2), [float]($rimR * 2))
    $navy = [System.Drawing.SolidBrush]::new([System.Drawing.ColorTranslator]::FromHtml('#0B1B3A'))
    $g.FillEllipse($navy, [float]($bx - $discR), [float]($by - $discR), [float]($discR * 2), [float]($discR * 2))
    $xPen = New-RoundPen '#FFFFFF' ([float](76 * $s))
    $arm = [float](80 * $s)
    $g.DrawLine($xPen, [float]($bx - $arm), [float]($by - $arm), [float]($bx + $arm), [float]($by + $arm))
    $g.DrawLine($xPen, [float]($bx + $arm), [float]($by - $arm), [float]($bx - $arm), [float]($by + $arm))

    $g.Dispose()
    return $bmp
}

$sizes = 16, 24, 32, 48, 64, 128, 256
$entries = @()
foreach ($sz in $sizes) {
    $bmp = New-IconBitmap $sz
    $ms = [System.IO.MemoryStream]::new()
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $entries += [pscustomobject]@{ Size = $sz; Bytes = $ms.ToArray() }
    if ($sz -eq 256) { $bmp.Save((Join-Path $outDir 'icon.png'), [System.Drawing.Imaging.ImageFormat]::Png) }
    if ($sz -eq 32) { $bmp.Save((Join-Path $outDir 'icon-32.png'), [System.Drawing.Imaging.ImageFormat]::Png) }
    $bmp.Dispose(); $ms.Dispose()
}

# Write ICO container
$icoPath = Join-Path $outDir 'icon.ico'
$fs = [System.IO.File]::Create($icoPath)
$bw = [System.IO.BinaryWriter]::new($fs)
$bw.Write([uint16]0); $bw.Write([uint16]1); $bw.Write([uint16]$entries.Count)
$offset = 6 + 16 * $entries.Count
foreach ($e in $entries) {
    $bw.Write([byte]$(if ($e.Size -ge 256) { 0 } else { $e.Size }))
    $bw.Write([byte]$(if ($e.Size -ge 256) { 0 } else { $e.Size }))
    $bw.Write([byte]0); $bw.Write([byte]0)
    $bw.Write([uint16]1); $bw.Write([uint16]32)
    $bw.Write([uint32]$e.Bytes.Length)
    $bw.Write([uint32]$offset)
    $offset += $e.Bytes.Length
}
foreach ($e in $entries) { $bw.Write($e.Bytes) }
$bw.Flush(); $bw.Dispose(); $fs.Dispose()
Write-Host "wrote $icoPath ($((Get-Item $icoPath).Length) bytes)"