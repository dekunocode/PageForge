param(
    [string] $SourcePath = (Join-Path $PSScriptRoot '..\assets\app-icon-source.png'),
    [string] $OutputDirectory = (Join-Path $PSScriptRoot '..\assets')
)

$ErrorActionPreference = 'Stop'

Add-Type -AssemblyName PresentationCore
Add-Type -AssemblyName WindowsBase

function Load-RgbaBitmap {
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
    $converted.Freeze()
    return $converted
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

    $sizes = @(16, 24, 32, 48, 64, 128, 256)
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
$sourceBitmap = Load-RgbaBitmap $SourcePath

$png256 = Resize-Bitmap $sourceBitmap 256
$pngPath = Join-Path $OutputDirectory 'app-icon.png'
$pngBytes = [byte[]](Convert-BitmapToPngBytes $png256)
[IO.File]::WriteAllBytes($pngPath, $pngBytes)

$iconPath = Join-Path $OutputDirectory 'app-icon.ico'
Write-MultiSizeIcon $sourceBitmap $iconPath

Write-Output "PNG: $pngPath ($([Math]::Round($pngBytes.Length / 1KB, 1)) KB)"
Write-Output "ICO: $iconPath ($([Math]::Round((Get-Item $iconPath).Length / 1KB, 1)) KB)"
