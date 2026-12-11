$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $repoRoot
try {
    cargo build --release

    $distDir = Join-Path $repoRoot "dist"
    New-Item -ItemType Directory -Force -Path $distDir | Out-Null

    $srcExe = Join-Path $repoRoot "target\release\pdf-syokunin.exe"
    $dstExe = Join-Path $distDir "四代目PDF職人.exe"
    Copy-Item -Path $srcExe -Destination $dstExe -Force

    $sizeMb = [Math]::Round((Get-Item $dstExe).Length / 1MB, 2)
    Write-Host "出力完了: $dstExe ($sizeMb MB)"
}
finally {
    Pop-Location
}
