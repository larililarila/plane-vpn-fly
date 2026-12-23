# Generates the 1024x1024 Plane VPN Fly app icon (opaque 24-bit PNG, no alpha)
# using System.Drawing, so no external tools or credentials are needed.
#
# Usage: powershell -ExecutionPolicy Bypass -File tools/make-app-icon.ps1

param(
    [string]$OutPath = ""
)

Add-Type -AssemblyName System.Drawing

$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
if ([string]::IsNullOrWhiteSpace($OutPath)) {
    $OutPath = Join-Path $repoRoot "ios\PlaneVPNFly\Assets.xcassets\AppIcon.appiconset\AppIcon.png"
}
$OutPath = [System.IO.Path]::GetFullPath($OutPath)
$outDir = Split-Path -Parent $OutPath
if (-not (Test-Path $outDir)) { New-Item -ItemType Directory -Path $outDir | Out-Null }

$size = 1024
$bmp = New-Object System.Drawing.Bitmap($size, $size, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
$g = [System.Drawing.Graphics]::FromImage($bmp)
$g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias
$g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
$g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
$full = New-Object System.Drawing.Rectangle(0, 0, $size, $size)

function C([int]$r, [int]$gr, [int]$b, [int]$a = 255) {
    return [System.Drawing.Color]::FromArgb($a, $r, $gr, $b)
}

$script:rng = New-Object System.Random(20261223)
function Rand([double]$min, [double]$max) { return $min + $script:rng.NextDouble() * ($max - $min) }

function Fill-Ellipse($graphics, [double]$cx, [double]$cy, [double]$rx, [double]$ry, $color) {
    $brush = New-Object System.Drawing.SolidBrush($color)
    $graphics.FillEllipse($brush, [single]($cx - $rx), [single]($cy - $ry), [single]($rx * 2), [single]($ry * 2))
    $brush.Dispose()
}

function Add-Glow($graphics, [double]$cx, [double]$cy, [double]$rx, [double]$ry, $color, [int]$alpha) {
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $path.AddEllipse([single]($cx - $rx), [single]($cy - $ry), [single]($rx * 2), [single]($ry * 2))
    $brush = New-Object System.Drawing.Drawing2D.PathGradientBrush($path)
    $center = C $color.R $color.G $color.B $alpha
    $edge = C $color.R $color.G $color.B 0
    $brush.CenterColor = $center
    $surround = New-Object 'System.Drawing.Color[]' $path.PointCount
    for ($i = 0; $i -lt $path.PointCount; $i++) { $surround[$i] = $edge }
    $brush.SurroundColors = $surround
    $graphics.FillPath($brush, $path)
    $brush.Dispose()
    $path.Dispose()
}

# --- Night sky background -------------------------------------------------
$bg = New-Object System.Drawing.Drawing2D.LinearGradientBrush($full, (C 4 7 21), (C 27 33 80), 90.0)
$g.FillRectangle($bg, $full)
$bg.Dispose()

Add-Glow $g 150 140 560 480 (C 59 91 219) 105
Add-Glow $g 930 520 480 460 (C 122 75 224) 60
Add-Glow $g 512 340 520 380 (C 232 116 59) 46
Add-Glow $g 512 1060 760 420 (C 33 48 107) 150

# --- Stars ----------------------------------------------------------------
for ($i = 0; $i -lt 280; $i++) {
    $x = Rand 0 $size
    $y = Rand 0 $size
    $pick = ($script:rng.NextDouble())
    $radius = 0.8 + [Math]::Pow((($script:rng.NextDouble())), 2.1) * 3.4
    $alpha = [int](80 + (($script:rng.NextDouble())) * 165)
    if ($pick -lt 0.70) { $col = C 255 255 255 $alpha }
    elseif ($pick -lt 0.87) { $col = C 246 183 86 $alpha }
    else { $col = C 191 215 255 $alpha }
    Fill-Ellipse $g $x $y $radius $radius $col
    if ($radius -gt 2.9) {
        Fill-Ellipse $g $x $y ($radius * 3.4) ($radius * 3.4) (C $col.R $col.G $col.B 22)
    }
}

for ($i = 0; $i -lt 12; $i++) {
    $x = Rand 40 ($size - 40)
    $y = Rand 30 820
    $s = Rand 9 22
    $col = if ((($script:rng.NextDouble())) -lt 0.55) { C 246 183 86 175 } else { C 255 255 255 185 }
    $pts = @(
        (New-Object System.Drawing.PointF([single]$x, [single]($y - $s))),
        (New-Object System.Drawing.PointF([single]($x + $s * 0.16), [single]($y - $s * 0.16))),
        (New-Object System.Drawing.PointF([single]($x + $s), [single]$y)),
        (New-Object System.Drawing.PointF([single]($x + $s * 0.16), [single]($y + $s * 0.16))),
        (New-Object System.Drawing.PointF([single]$x, [single]($y + $s))),
        (New-Object System.Drawing.PointF([single]($x - $s * 0.16), [single]($y + $s * 0.16))),
        (New-Object System.Drawing.PointF([single]($x - $s), [single]$y)),
        (New-Object System.Drawing.PointF([single]($x - $s * 0.16), [single]($y - $s * 0.16)))
    )
    $brush = New-Object System.Drawing.SolidBrush($col)
    $g.FillPolygon($brush, $pts)
    $brush.Dispose()
    Fill-Ellipse $g $x $y ($s * 0.42) ($s * 0.42) (C $col.R $col.G $col.B 70)
}

# --- Painted cloud --------------------------------------------------------
$w = $size
$h = $size
$puffs = @(
    @(0.50, 0.29, 0.115, 0.085),
    @(0.61, 0.355, 0.100, 0.085),
    @(0.71, 0.445, 0.095, 0.080),
    @(0.40, 0.365, 0.105, 0.085),
    @(0.29, 0.45, 0.095, 0.080),
    @(0.22, 0.545, 0.080, 0.065),
    @(0.79, 0.545, 0.075, 0.060),
    @(0.50, 0.43, 0.19, 0.13),
    @(0.36, 0.52, 0.17, 0.115),
    @(0.64, 0.52, 0.17, 0.115),
    @(0.50, 0.565, 0.29, 0.10)
)

# Soft gold halo behind the cloud.
foreach ($p in $puffs) {
    Add-Glow $g ($p[0] * $w) ($p[1] * $h) ($p[2] * $w * 1.32) ($p[3] * $h * 1.36) (C 246 183 86) 70
}

# Cool shadow shifted down and right.
foreach ($p in $puffs) {
    $cx = ($p[0] + 0.016) * $w
    $cy = ($p[1] + 0.034) * $h
    Fill-Ellipse $g $cx $cy ($p[2] * $w * 1.03) ($p[3] * $h * 1.05) (C 43 76 155 230)
}
Fill-Ellipse $g (0.50 * $w) (0.62 * $h) (0.34 * $w) (0.062 * $h) (C 46 52 150 200)

# Main body puffs: warm-to-cool gradient inside every puff.
$gradColors = @(
    (C 255 240 200), (C 246 183 86), (C 243 154 62),
    (C 232 116 59), (C 92 155 245), (C 59 95 196)
)
$gradPositions = @(0.0, 0.22, 0.42, 0.62, 0.82, 1.0)
foreach ($p in $puffs) {
    $rx = $p[2] * $w
    $ry = $p[3] * $h
    $rect = New-Object System.Drawing.RectangleF(
        [single]($p[0] * $w - $rx), [single]($p[1] * $h - $ry),
        [single]($rx * 2), [single]($ry * 2))
    $brush = New-Object System.Drawing.Drawing2D.LinearGradientBrush($rect, (C 255 240 200), (C 59 95 196), 58.0)
    $blend = New-Object System.Drawing.Drawing2D.ColorBlend(6)
    $blend.Colors = $gradColors
    $blend.Positions = $gradPositions
    $brush.InterpolationColors = $blend
    $g.FillEllipse($brush, $rect)
    $brush.Dispose()
}

# Cream-gold highlights on the upper-left of the bigger puffs.
foreach ($p in $puffs) {
    if ($p[2] -ge 0.09) {
        $cx = ($p[0] - $p[2] * 0.22) * $w
        $cy = ($p[1] - $p[3] * 0.30) * $h
        Fill-Ellipse $g $cx $cy ($p[2] * $w * 0.58) ($p[3] * $h * 0.58) (C 255 235 194 150)
    }
}

# Blue/indigo shadows on the lower-right.
foreach ($p in $puffs) {
    if ($p[2] -ge 0.085) {
        $cx = ($p[0] + $p[2] * 0.30) * $w
        $cy = ($p[1] + $p[3] * 0.36) * $h
        Fill-Ellipse $g $cx $cy ($p[2] * $w * 0.62) ($p[3] * $h * 0.62) (C 70 130 235 115)
    }
}
Fill-Ellipse $g (0.50 * $w) (0.60 * $h) (0.30 * $w) (0.055 * $h) (C 45 80 184 160)

# Painterly brush dabs around the contour.
$dabPalette = @(
    @(246, 183, 86, 140), @(243, 154, 62, 128), @(232, 116, 59, 115),
    @(92, 155, 245, 128), @(191, 215, 255, 115), @(123, 92, 214, 96),
    @(255, 240, 200, 140)
)
for ($i = 0; $i -lt 86; $i++) {
    $angle = ($script:rng.NextDouble()) * [Math]::PI * 2
    $dist = 0.55 + ($script:rng.NextDouble()) * 0.55
    $cx = (0.5 + [Math]::Cos($angle) * 0.30 * $dist * 1.05) * $w
    $cy = (0.50 + [Math]::Sin($angle) * 0.21 * $dist * 0.95) * $h
    $rw = (0.018 + ($script:rng.NextDouble()) * 0.036) * $w
    $rh = (0.010 + ($script:rng.NextDouble()) * 0.022) * $h
    $c = $dabPalette[$script:rng.Next(0, $dabPalette.Count)]
    Fill-Ellipse $g $cx $cy $rw $rh (C $c[0] $c[1] $c[2] $c[3])
}

# Splatter dots around the cloud edges.
for ($i = 0; $i -lt 28; $i++) {
    $angle = ($script:rng.NextDouble()) * [Math]::PI * 2
    $dist = 0.36 + ($script:rng.NextDouble()) * 0.16
    $cx = (0.5 + [Math]::Cos($angle) * $dist) * $w
    $cy = (0.52 + [Math]::Sin($angle) * $dist * 0.72) * $h
    $radius = 2.2 + ($script:rng.NextDouble()) * 5.4
    $col = if ((($script:rng.NextDouble())) -lt 0.5) { C 246 183 86 150 } else { C 191 215 255 140 }
    Fill-Ellipse $g $cx $cy $radius $radius $col
}

# Warm rim strokes along the top-left contour.
$rimPenColor = C 255 243 214 105
foreach ($p in @(@(0.50, 0.29, 0.115, 0.085), @(0.40, 0.365, 0.105, 0.085), @(0.61, 0.355, 0.100, 0.085), @(0.29, 0.45, 0.095, 0.080))) {
    $cx = $p[0] * $w
    $cy = ($p[1] - $p[3] * 0.24) * $h
    $rx = $p[2] * $w * 0.74
    $ry = $p[3] * $h * 0.74
    $pen = New-Object System.Drawing.Pen($rimPenColor, 5.0)
    $g.DrawEllipse($pen, [single]($cx - $rx), [single]($cy - $ry), [single]($rx * 2), [single]($ry * 2))
    $pen.Dispose()
}

# --- Paper plane and its golden trail ------------------------------------
for ($i = 0; $i -lt 18; $i++) {
    $t = $i / 17.0
    $px = 635 + (748 - 635) * $t
    $py = 388 + (262 - 388) * $t + [Math]::Sin($t * [Math]::PI) * 18
    $radius = 2.0 + (1 - $t) * 4.2
    Fill-Ellipse $g $px $py ($radius * 1.9) ($radius * 1.9) (C 246 183 86 42)
    Fill-Ellipse $g $px $py $radius $radius (C 255 222 150 210)
}

# Warm glow behind the plane.
Add-Glow $g 820 208 150 120 (C 246 183 86) 110

# Wing (bright).
$wing = @(
    (New-Object System.Drawing.PointF(884, 146)),
    (New-Object System.Drawing.PointF(724, 222)),
    (New-Object System.Drawing.PointF(806, 244))
)
$wingRect = New-Object System.Drawing.RectangleF(724, 146, 160, 98)
$wingBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush($wingRect, (C 255 255 255), (C 255 226 160), 35.0)
$g.FillPolygon($wingBrush, $wing)
$wingBrush.Dispose()

# Keel (darker, with a cool shadow edge).
$keel = @(
    (New-Object System.Drawing.PointF(806, 244)),
    (New-Object System.Drawing.PointF(724, 222)),
    (New-Object System.Drawing.PointF(776, 290))
)
$keelRect = New-Object System.Drawing.RectangleF(724, 222, 82, 68)
$keelBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush($keelRect, (C 246 183 86), (C 214 122 58), 60.0)
$g.FillPolygon($keelBrush, $keel)
$keelBrush.Dispose()

# Centre fold highlight.
$foldPen = New-Object System.Drawing.Pen((C 255 255 255 190), 4.0)
$g.DrawLine($foldPen, [single]884, [single]146, [single]806, [single]244)
$foldPen.Dispose()

$keelEdge = New-Object System.Drawing.Pen((C 150 80 40 120), 3.0)
$g.DrawLine($keelEdge, [single]806, [single]244, [single]776, [single]290)
$keelEdge.Dispose()

# Sparkles near the plane.
foreach ($sp in @(@(690, 180, 14), @(890, 300, 11), @(650, 300, 8), @(830, 120, 9))) {
    $x = $sp[0]; $y = $sp[1]; $s = $sp[2]
    $col = C 255 232 176 205
    Fill-Ellipse $g $x $y ($s * 0.34) ($s * 0.34) $col
    $pen = New-Object System.Drawing.Pen($col, 3.0)
    $g.DrawLine($pen, [single]($x - $s), [single]$y, [single]($x + $s), [single]$y)
    $g.DrawLine($pen, [single]$x, [single]($y - $s), [single]$x, [single]($y + $s))
    $pen.Dispose()
}

$g.Dispose()
$bmp.Save($OutPath, [System.Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()

$file = Get-Item $OutPath
Write-Output ("Saved {0} ({1} bytes, {2}x{3}, 24bpp RGB)" -f $file.FullName, $file.Length, $size, $size)
