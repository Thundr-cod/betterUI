# Renders assets/betterui.ico (and assets/social-preview.png) from the same 96-unit geometry as
# assets/betterui.svg. Sizes up to 32 px snap every edge to whole pixels so
# the strokes stay sharp in the tray and in Explorer's small views.
#
# Run from the repo root (Windows PowerShell 5.1 or PowerShell 7):
#   powershell -ExecutionPolicy Bypass -File tools\make-icon.ps1
# Optional: -PreviewDir <folder> also writes each size as a PNG.

param([string]$PreviewDir = "")

Add-Type -AssemblyName System.Drawing
$ErrorActionPreference = "Stop"

$sizes = 16, 20, 24, 32, 40, 48, 64, 96, 128, 256
# The U is indigo; the bar above it is a pale indigo, a lighter step of the same hue.
$uColor = [System.Drawing.Color]::FromArgb(255, 0x63, 0x66, 0xf1)
$barColor = [System.Drawing.Color]::FromArgb(255, 0xc7, 0xc9, 0xfb)

function New-RoundRect([single]$x, [single]$y, [single]$w, [single]$h, [single]$r) {
    $r = [Math]::Min($r, [Math]::Min($w, $h) / 2)
    $d = 2 * $r
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    $p
}

function Render-Icon([int]$size) {
    $s = $size / 96.0
    $snap = $size -le 32
    $px = { param($v) if ($snap) { [Math]::Round($v * $s) } else { $v * $s } }

    $bmp = New-Object System.Drawing.Bitmap $size, $size, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)

    # The U (screen): outer edge minus inner edge, flat open top.
    $ox1 = & $px 12; $ox2 = & $px 84; $top = & $px 26; $ob = & $px 90
    $ix1 = & $px 27.5; $ix2 = & $px 68.5; $ib = & $px 75
    $ro = [Math]::Min(31 * $s, ($ox2 - $ox1) / 2)
    $ri = [Math]::Min(15.75 * $s, [Math]::Min(($ix2 - $ix1) / 2, $ib - $top))
    $u = New-Object System.Drawing.Drawing2D.GraphicsPath
    $u.AddLine([single]$ox1, [single]$top, [single]$ox1, [single]($ob - $ro))
    $u.AddArc([single]$ox1, [single]($ob - 2 * $ro), [single](2 * $ro), [single](2 * $ro), 180, -90)
    $u.AddArc([single]($ox2 - 2 * $ro), [single]($ob - 2 * $ro), [single](2 * $ro), [single](2 * $ro), 90, -90)
    $u.AddLine([single]$ox2, [single]($ob - $ro), [single]$ox2, [single]$top)
    $u.AddLine([single]$ix2, [single]$top, [single]$ix2, [single]($ib - $ri))
    $u.AddArc([single]($ix2 - 2 * $ri), [single]($ib - 2 * $ri), [single](2 * $ri), [single](2 * $ri), 0, 90)
    $u.AddArc([single]$ix1, [single]($ib - 2 * $ri), [single](2 * $ri), [single](2 * $ri), 90, 90)
    $u.AddLine([single]$ix1, [single]($ib - $ri), [single]$ix1, [single]$top)
    $u.CloseFigure()
    $g.FillPath((New-Object System.Drawing.SolidBrush $uColor), $u)

    # The bar, floating above the screen.
    $bx1 = & $px 12; $bx2 = & $px 84; $by1 = & $px 6; $by2 = & $px 18
    $bp = New-RoundRect $bx1 $by1 ($bx2 - $bx1) ($by2 - $by1) (($by2 - $by1) / 2)
    $g.FillPath((New-Object System.Drawing.SolidBrush $barColor), $bp)

    $g.Dispose()
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    if ($PreviewDir) { $bmp.Save((Join-Path $PreviewDir "betterui-$size.png"), [System.Drawing.Imaging.ImageFormat]::Png) }
    $bmp.Dispose()
    , $ms.ToArray()
}

$images = foreach ($size in $sizes) { , (Render-Icon $size) }

# .ico: header, one 16-byte entry per size, then the PNG data.
$out = New-Object System.IO.MemoryStream
$w = New-Object System.IO.BinaryWriter $out
$w.Write([UInt16]0); $w.Write([UInt16]1); $w.Write([UInt16]$sizes.Count)
$offset = 6 + 16 * $sizes.Count
for ($i = 0; $i -lt $sizes.Count; $i++) {
    $dim = if ($sizes[$i] -ge 256) { 0 } else { $sizes[$i] }
    $w.Write([byte]$dim); $w.Write([byte]$dim); $w.Write([byte]0); $w.Write([byte]0)
    $w.Write([UInt16]1); $w.Write([UInt16]32)
    $w.Write([UInt32]$images[$i].Length); $w.Write([UInt32]$offset)
    $offset += $images[$i].Length
}
foreach ($img in $images) { $w.Write($img) }
$w.Flush()
$dest = Join-Path (Get-Location) "assets\betterui.ico"
[System.IO.File]::WriteAllBytes($dest, $out.ToArray())
Write-Output "wrote $dest ($($out.Length) bytes, sizes $($sizes -join ', '))"

# GitHub social preview (shown when the repo link is shared): 1280x640, the
# size GitHub asks for, with everything well inside its edges so crops on
# other sites don't cut it. Upload it under the repo's Settings > General >
# Social preview; GitHub doesn't read it from the repo.
$W = 1280; $H = 640
$card = New-Object System.Drawing.Bitmap $W, $H
$g = [System.Drawing.Graphics]::FromImage($card)
$g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
$g.TextRenderingHint = [System.Drawing.Text.TextRenderingHint]::AntiAliasGridFit
$g.InterpolationMode = [System.Drawing.Drawing2D.InterpolationMode]::HighQualityBicubic
$g.Clear([System.Drawing.Color]::FromArgb(255, 0x16, 0x17, 0x1c))
$ms = New-Object System.IO.MemoryStream (, (Render-Icon 220))
$mark = [System.Drawing.Image]::FromStream($ms)
$g.DrawImage($mark, 152, 210, 220, 220)
$title = New-Object System.Drawing.Font "Segoe UI Variable Display", 96, ([System.Drawing.FontStyle]::Bold), ([System.Drawing.GraphicsUnit]::Pixel)
$tag = New-Object System.Drawing.Font "Segoe UI Variable Text", 36, ([System.Drawing.FontStyle]::Regular), ([System.Drawing.GraphicsUnit]::Pixel)
$g.DrawString("betterUI", $title, (New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::White)), 422, 222)
$g.DrawString("A faster, lighter taskbar for your computer", $tag, (New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 0xc7, 0xc9, 0xfb))), 428, 352)
$g.Dispose()
$dest = Join-Path (Get-Location) "assets\social-preview.png"
$card.Save($dest, [System.Drawing.Imaging.ImageFormat]::Png)
$card.Dispose(); $mark.Dispose()
Write-Output "wrote $dest"
