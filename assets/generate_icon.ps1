# Generates multi-size assets/fan.ico (16, 24, 32, 48, 64, 128, 256) and preview PNG
# matching the exact vector geometry of assets/logo.svg using .NET System.Drawing (GDI+ AA).

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing

$outIco = Join-Path $PSScriptRoot 'fan.ico'
$previewPng = Join-Path $PSScriptRoot 'logo_preview.png'
$sizes = @(16, 24, 32, 48, 64, 128, 256)

function Render-LogoBitmap([int]$size) {
    # Render at 256x256 master or direct size with high-quality AA
    $bmp = New-Object System.Drawing.Bitmap($size, $size, [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::HighQuality
    $g.PixelOffsetMode = [System.Drawing.Drawing2D.PixelOffsetMode]::HighQuality
    $g.CompositingQuality = [System.Drawing.Drawing2D.CompositingQuality]::HighQuality
    $g.Clear([System.Drawing.Color]::Transparent)

    $s = [float]($size / 256.0)
    $pt = { param($x, $y) New-Object System.Drawing.PointF(([float]($x * $s)), ([float]($y * $s))) }

    # 1. Chamfered Octagon Armor Backing
    $armorPts = [System.Drawing.PointF[]]@(
        (& $pt 38 10), (& $pt 218 10), (& $pt 246 38), (& $pt 246 218),
        (& $pt 218 246), (& $pt 38 246), (& $pt 10 218), (& $pt 10 38)
    )
    $bgBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        (New-Object System.Drawing.PointF(0, 0)),
        (New-Object System.Drawing.PointF($size, $size)),
        [System.Drawing.Color]::FromArgb(255, 32, 35, 41),
        [System.Drawing.Color]::FromArgb(255, 17, 19, 22)
    )
    $g.FillPolygon($bgBrush, $armorPts)
    $bgBrush.Dispose()

    $borderW = [Math]::Max(1.0, [float](6.0 * $s))
    $borderPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(255, 58, 63, 72), $borderW)
    $g.DrawPolygon($borderPen, $armorPts)
    $borderPen.Dispose()

    if ($size -ge 32) {
        $accentPen = New-Object System.Drawing.Pen([System.Drawing.Color]::FromArgb(145, 229, 142, 26), [Math]::Max(1.0, [float](3.0 * $s)))
        $g.DrawLine($accentPen, (& $pt 76 24), (& $pt 180 24))
        $accentPen.Dispose()
    }

    # Brushes for TUF Amber & Brushed Steel
    $amberBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        (New-Object System.Drawing.PointF(0, [float](50 * $s))),
        (New-Object System.Drawing.PointF(0, [float](210 * $s))),
        [System.Drawing.Color]::FromArgb(255, 246, 176, 38),
        [System.Drawing.Color]::FromArgb(255, 223, 126, 16)
    )
    $steelBrush = New-Object System.Drawing.Drawing2D.LinearGradientBrush(
        (New-Object System.Drawing.PointF(0, [float](50 * $s))),
        (New-Object System.Drawing.PointF(0, [float](120 * $s))),
        [System.Drawing.Color]::FromArgb(255, 242, 244, 248),
        [System.Drawing.Color]::FromArgb(255, 184, 192, 204)
    )

    # 2. TUF Wings
    $wLeftOuter = [System.Drawing.PointF[]]@((& $pt 44 54), (& $pt 80 75), (& $pt 80 152), (& $pt 44 131))
    $wLeftInner = [System.Drawing.PointF[]]@((& $pt 90 81), (& $pt 123 100), (& $pt 123 200), (& $pt 90 181))
    $wRightInner = [System.Drawing.PointF[]]@((& $pt 133 100), (& $pt 166 81), (& $pt 166 181), (& $pt 133 200))
    $wRightTop = [System.Drawing.PointF[]]@((& $pt 176 75), (& $pt 212 54), (& $pt 212 92), (& $pt 176 113))
    $wRightBot = [System.Drawing.PointF[]]@((& $pt 176 125), (& $pt 212 104), (& $pt 212 131), (& $pt 176 152))

    $g.FillPolygon($amberBrush, $wLeftOuter)
    $g.FillPolygon($amberBrush, $wLeftInner)
    $g.FillPolygon($amberBrush, $wRightInner)
    $g.FillPolygon($steelBrush, $wRightTop)
    $g.FillPolygon($amberBrush, $wRightBot)

    # 3. Thermal Core Diamond
    $diamond = [System.Drawing.PointF[]]@((& $pt 128 208), (& $pt 139 219), (& $pt 128 230), (& $pt 117 219))
    $coreBrush = New-Object System.Drawing.SolidBrush([System.Drawing.Color]::FromArgb(255, 246, 176, 38))
    $g.FillPolygon($coreBrush, $diamond)

    $amberBrush.Dispose()
    $steelBrush.Dispose()
    $coreBrush.Dispose()
    $g.Dispose()
    return $bmp
}

$pngBlobs = @()
foreach ($sz in $sizes) {
    $bmp = Render-LogoBitmap $sz
    $ms = New-Object System.IO.MemoryStream
    $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
    $bytes = $ms.ToArray()
    $pngBlobs += ,@($sz, $bytes)
    if ($sz -eq 256) {
        [System.IO.File]::WriteAllBytes($previewPng, $bytes)
    }
    $ms.Dispose()
    $bmp.Dispose()
}

# Assemble standard multi-size PNG-compressed ICO
$icoStream = New-Object System.IO.MemoryStream
$bw = New-Object System.IO.BinaryWriter($icoStream)

# ICONDIR header
$bw.Write([uint16]0)                  # Reserved
$bw.Write([uint16]1)                  # Type = 1 (ICO)
$bw.Write([uint16]$pngBlobs.Count)    # Image count

$offset = 6 + 16 * $pngBlobs.Count
foreach ($entry in $pngBlobs) {
    $sz = $entry[0]
    $data = $entry[1]
    $dimByte = if ($sz -ge 256) { [byte]0 } else { [byte]$sz }
    $bw.Write($dimByte)               # Width
    $bw.Write($dimByte)               # Height
    $bw.Write([byte]0)                # Color palette
    $bw.Write([byte]0)                # Reserved
    $bw.Write([uint16]1)              # Color planes
    $bw.Write([uint16]32)             # Bits per pixel
    $bw.Write([uint32]$data.Length)   # Image data size
    $bw.Write([uint32]$offset)        # Offset
    $offset += $data.Length
}

foreach ($entry in $pngBlobs) {
    $bw.Write($entry[1])
}

$bw.Flush()
[System.IO.File]::WriteAllBytes($outIco, $icoStream.ToArray())
$bw.Dispose()
$icoStream.Dispose()

Write-Host "Generated multi-size ICO: $outIco ($($sizes -join ', ')px)" -ForegroundColor Green
