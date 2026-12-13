# Regenerates assets/kyyboard.ico and assets/kyyboard-off.ico.
# Usage: powershell -ExecutionPolicy Bypass -File scripts/make-icons.ps1
Add-Type -AssemblyName System.Drawing
$ErrorActionPreference = 'Stop'
$assets = Join-Path $PSScriptRoot '..\assets'

function New-RoundedPath([float]$x, [float]$y, [float]$w, [float]$h, [float]$r) {
    $p = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $r * 2
    $p.AddArc($x, $y, $d, $d, 180, 90)
    $p.AddArc($x + $w - $d, $y, $d, $d, 270, 90)
    $p.AddArc($x + $w - $d, $y + $h - $d, $d, $d, 0, 90)
    $p.AddArc($x, $y + $h - $d, $d, $d, 90, 90)
    $p.CloseFigure()
    return $p
}

function New-IconPng([int]$s, [bool]$on) {
    $bmp = New-Object System.Drawing.Bitmap $s, $s, ([System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = 'AntiAlias'
    $g.TextRenderingHint = 'AntiAliasGridFit'
    $g.Clear([System.Drawing.Color]::Transparent)
    $m = [Math]::Max(0.5, $s * 0.03)
    $tile = New-RoundedPath $m $m ($s - 2 * $m) ($s - 2 * $m) ($s * 0.24)
    $top = if ($on) { [System.Drawing.Color]::FromArgb(255, 46, 48, 56) } else { [System.Drawing.Color]::FromArgb(255, 58, 58, 62) }
    $bot = if ($on) { [System.Drawing.Color]::FromArgb(255, 22, 23, 28) } else { [System.Drawing.Color]::FromArgb(255, 40, 40, 44) }
    $brush = New-Object System.Drawing.Drawing2D.LinearGradientBrush (New-Object System.Drawing.PointF 0, 0), (New-Object System.Drawing.PointF 0, $s), $top, $bot
    $g.FillPath($brush, $tile)
    $pen = New-Object System.Drawing.Pen ([System.Drawing.Color]::FromArgb(60, 255, 255, 255)), ([Math]::Max(1, $s / 32))
    $g.DrawPath($pen, $tile)
    $fg = if ($on) { [System.Drawing.Color]::FromArgb(255, 245, 245, 246) } else { [System.Drawing.Color]::FromArgb(255, 150, 150, 156) }
    $font = New-Object System.Drawing.Font 'Segoe UI Semibold', ($s * 0.56), ([System.Drawing.FontStyle]::Regular), ([System.Drawing.GraphicsUnit]::Pixel)
    $fmt = New-Object System.Drawing.StringFormat
    $fmt.Alignment = 'Center'; $fmt.LineAlignment = 'Center'
    $g.DrawString('K', $font, (New-Object System.Drawing.SolidBrush $fg), (New-Object System.Drawing.RectangleF 0, ($s * 0.02), $s, $s), $fmt)
    if ($on) {
        $d = [Math]::Max(3, $s * 0.2)
        $g.FillEllipse((New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 233, 181, 98))), ($s - $d - $s * 0.12), ($s * 0.12), $d, $d)
    }
    $g.Dispose()
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    return , $ms.ToArray()
}

function Write-Ico([string]$path, [bool]$on) {
    $sizes = 16, 20, 24, 32, 40, 48, 64, 256
    $pngs = @(); foreach ($s in $sizes) { $pngs += , (New-IconPng $s $on) }
    $fs = [System.IO.File]::Create($path)
    $bw = New-Object System.IO.BinaryWriter $fs
    $bw.Write([UInt16]0); $bw.Write([UInt16]1); $bw.Write([UInt16]$sizes.Count)
    $offset = 6 + 16 * $sizes.Count
    for ($i = 0; $i -lt $sizes.Count; $i++) {
        $s = $sizes[$i]; $len = $pngs[$i].Length
        $dim = if ($s -ge 256) { 0 } else { $s }
        $bw.Write([byte]$dim); $bw.Write([byte]$dim); $bw.Write([byte]0); $bw.Write([byte]0)
        $bw.Write([UInt16]1); $bw.Write([UInt16]32); $bw.Write([UInt32]$len); $bw.Write([UInt32]$offset)
        $offset += $len
    }
    foreach ($p in $pngs) { $bw.Write($p) }
    $bw.Close()
}

Write-Ico (Join-Path $assets 'kyyboard.ico') $true
Write-Ico (Join-Path $assets 'kyyboard-off.ico') $false
Write-Host 'Icons written to assets/'
