param(
    [string] $SourcePath = (Join-Path $PSScriptRoot '..\assets\app-icon-source.png'),
    [string] $OutputDirectory = (Join-Path $PSScriptRoot '..\assets')
)

$ErrorActionPreference = 'Stop'

Add-Type -AssemblyName PresentationCore
Add-Type -AssemblyName WindowsBase

function Convert-ChromaKeyToTransparentBitmap {
    param([string] $Path)

    $absolutePath = (Resolve-Path -LiteralPath $Path).Path
    $source = [System.Windows.Media.Imaging.BitmapImage]::new()
    $source.BeginInit()
    $source.CacheOption = [System.Windows.Media.Imaging.BitmapCacheOption]::OnLoad
    $source.UriSource = [Uri]::new($absolutePath)
    $source.EndInit()
    $source.Freeze()

    $converted = [System.Windows.Media.Imaging.FormatConvertedBitmap]::new(
        $source,
        [System.Windows.Media.PixelFormats]::Bgra32,
        $null,
        0)

    $width = $converted.PixelWidth
    $height = $converted.PixelHeight
    $stride = $width * 4
    $pixels = [byte[]]::new($stride * $height)
    $converted.CopyPixels($pixels, $stride, 0)

    $borderBlue = [Collections.Generic.List[byte]]::new()
    $borderGreen = [Collections.Generic.List[byte]]::new()
    $borderRed = [Collections.Generic.List[byte]]::new()
    $sampleStep = [Math]::Max(1, [Math]::Floor([Math]::Min($width, $height) / 256))

    for ($x = 0; $x -lt $width; $x += $sampleStep) {
        foreach ($y in @(0, ($height - 1))) {
            $offset = ($y * $stride) + ($x * 4)
            $borderBlue.Add($pixels[$offset])
            $borderGreen.Add($pixels[$offset + 1])
            $borderRed.Add($pixels[$offset + 2])
        }
    }

    for ($y = 0; $y -lt $height; $y += $sampleStep) {
        foreach ($x in @(0, ($width - 1))) {
            $offset = ($y * $stride) + ($x * 4)
            $borderBlue.Add($pixels[$offset])
            $borderGreen.Add($pixels[$offset + 1])
            $borderRed.Add($pixels[$offset + 2])
        }
    }

    $middle = [Math]::Floor($borderBlue.Count / 2)
    $keyBlue = [double](($borderBlue | Sort-Object)[$middle])
    $keyGreen = [double](($borderGreen | Sort-Object)[$middle])
    $keyRed = [double](($borderRed | Sort-Object)[$middle])
    $transparentDistance = 48.0
    $opaqueDistance = 190.0

    for ($offset = 0; $offset -lt $pixels.Length; $offset += 4) {
        $blue = [double]$pixels[$offset]
        $green = [double]$pixels[$offset + 1]
        $red = [double]$pixels[$offset + 2]

        $distance = [Math]::Sqrt(
            [Math]::Pow($blue - $keyBlue, 2) +
            [Math]::Pow($green - $keyGreen, 2) +
            [Math]::Pow($red - $keyRed, 2))

        if ($distance -le $transparentDistance) {
            $pixels[$offset + 3] = 0
            continue
        }

        if ($distance -ge $opaqueDistance) {
            $pixels[$offset + 3] = 255
            continue
        }

        $alpha = ($distance - $transparentDistance) / ($opaqueDistance - $transparentDistance)
        $pixels[$offset] = [byte][Math]::Clamp(
            [Math]::Round(($blue - ((1.0 - $alpha) * $keyBlue)) / $alpha), 0, 255)
        $pixels[$offset + 1] = [byte][Math]::Clamp(
            [Math]::Round(($green - ((1.0 - $alpha) * $keyGreen)) / $alpha), 0, 255)
        $pixels[$offset + 2] = [byte][Math]::Clamp(
            [Math]::Round(($red - ((1.0 - $alpha) * $keyRed)) / $alpha), 0, 255)
        $pixels[$offset + 3] = [byte][Math]::Round(255.0 * $alpha)
    }

    $result = [System.Windows.Media.Imaging.BitmapSource]::Create(
        $width,
        $height,
        $source.DpiX,
        $source.DpiY,
        [System.Windows.Media.PixelFormats]::Bgra32,
        $null,
        $pixels,
        $stride)
    $result.Freeze()
    return $result
}

function Convert-BitmapToPngBytes {
    param([System.Windows.Media.Imaging.BitmapSource] $Bitmap)

    $encoder = [System.Windows.Media.Imaging.PngBitmapEncoder]::new()
    $encoder.Frames.Add([System.Windows.Media.Imaging.BitmapFrame]::Create($Bitmap))
    $stream = [IO.MemoryStream]::new()
    try {
        $encoder.Save($stream)
        return ,$stream.ToArray()
    }
    finally {
        $stream.Dispose()
    }
}

function Resize-Bitmap {
    param(
        [System.Windows.Media.Imaging.BitmapSource] $Bitmap,
        [int] $Size
    )

    $scaleX = $Size / [double]$Bitmap.PixelWidth
    $scaleY = $Size / [double]$Bitmap.PixelHeight
    $resized = [System.Windows.Media.Imaging.TransformedBitmap]::new(
        $Bitmap,
        [System.Windows.Media.ScaleTransform]::new($scaleX, $scaleY))
    $resized.Freeze()
    return $resized
}

function Write-MultiSizeIcon {
    param(
        [System.Windows.Media.Imaging.BitmapSource] $Bitmap,
        [string] $Path
    )

    $sizes = @(16, 20, 24, 32, 40, 48, 64, 128, 256)
    $frames = [Collections.Generic.List[byte[]]]::new()
    foreach ($size in $sizes) {
        $frames.Add([byte[]](Convert-BitmapToPngBytes (Resize-Bitmap $Bitmap $size)))
    }

    $stream = [IO.File]::Create($Path)
    $writer = [IO.BinaryWriter]::new($stream)
    try {
        $writer.Write([uint16]0)
        $writer.Write([uint16]1)
        $writer.Write([uint16]$sizes.Count)

        $offset = 6 + (16 * $sizes.Count)
        for ($index = 0; $index -lt $sizes.Count; $index++) {
            $sizeByte = if ($sizes[$index] -eq 256) { 0 } else { $sizes[$index] }
            $writer.Write([byte]$sizeByte)
            $writer.Write([byte]$sizeByte)
            $writer.Write([byte]0)
            $writer.Write([byte]0)
            $writer.Write([uint16]1)
            $writer.Write([uint16]32)
            $writer.Write([uint32]$frames[$index].Length)
            $writer.Write([uint32]$offset)
            $offset += $frames[$index].Length
        }

        foreach ($frame in $frames) {
            $writer.Write($frame)
        }
    }
    finally {
        $writer.Dispose()
        $stream.Dispose()
    }
}

$null = New-Item -ItemType Directory -Path $OutputDirectory -Force
$transparentBitmap = Convert-ChromaKeyToTransparentBitmap $SourcePath

# EXEサイズを軽量に保つため、埋め込み用PNGは512x512に最適化する
$png512 = Resize-Bitmap $transparentBitmap 512
$pngPath = Join-Path $OutputDirectory 'app-icon.png'
$pngBytes = [byte[]](Convert-BitmapToPngBytes $png512)
[IO.File]::WriteAllBytes($pngPath, $pngBytes)

$iconPath = Join-Path $OutputDirectory 'app-icon.ico'
Write-MultiSizeIcon $transparentBitmap $iconPath

Write-Output "PNG: $pngPath ($([Math]::Round($pngBytes.Length / 1KB, 1)) KB)"
Write-Output "ICO: $iconPath ($([Math]::Round((Get-Item $iconPath).Length / 1KB, 1)) KB)"
