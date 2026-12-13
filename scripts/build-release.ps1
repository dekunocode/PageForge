[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
$oldLocation = Get-Location
try {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) { throw 'Rust Cargo was not found; install the stable Rust toolchain first.' }
    $pdfium = Join-Path $repoRoot 'native\pdfium.dll'
    if (-not (Test-Path -LiteralPath $pdfium -PathType Leaf)) { throw "Required bundled PDFium DLL is missing: $pdfium" }
    Push-Location $repoRoot
    cargo build --locked --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }

    $distDir = Join-Path $repoRoot 'dist'
    New-Item -ItemType Directory -Force -Path $distDir | Out-Null
    $srcExe = Join-Path $repoRoot 'target\release\pdf-syokunin.exe'
    $dstExe = Join-Path $distDir '四代目PDF職人.exe'
    if (-not (Test-Path -LiteralPath $srcExe -PathType Leaf)) { throw "Build output was not found: $srcExe" }
    Copy-Item -LiteralPath $srcExe -Destination $dstExe -Force

    $file = Get-Item -LiteralPath $dstExe
    $sizeMb = [Math]::Round($file.Length / 1MB, 2)
    $sha256 = (Get-FileHash -LiteralPath $dstExe -Algorithm SHA256).Hash
    Write-Output "出力完了: $dstExe"
    Write-Output "サイズ: $($file.Length) bytes ($sizeMb MiB)"
    Write-Output "SHA-256: $sha256"
}
finally {
    if ((Get-Location).Path -ne $oldLocation.Path) { Pop-Location }
}
