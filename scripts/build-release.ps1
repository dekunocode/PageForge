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
    $srcExe = Join-Path $repoRoot 'target\release\pageforge.exe'
    $dstExe = Join-Path $distDir 'PageForge.exe'
    if (-not (Test-Path -LiteralPath $srcExe -PathType Leaf)) { throw "Build output was not found: $srcExe" }
    Copy-Item -LiteralPath $srcExe -Destination $dstExe -Force

    $zipName = 'PageForge-win-x64.zip'
    $dstZip = Join-Path $distDir $zipName
    $dstZipSha = Join-Path $distDir "$zipName.sha256"
    if (Test-Path -LiteralPath $dstZip) {
        Remove-Item -LiteralPath $dstZip -Force
    }
    $archiveInputs = @(
        $dstExe,
        (Join-Path $repoRoot 'LICENSE'),
        (Join-Path $repoRoot 'THIRD-PARTY-NOTICES.txt')
    )
    Compress-Archive -LiteralPath $archiveInputs -DestinationPath $dstZip -Force

    $exeFile = Get-Item -LiteralPath $dstExe
    $exeSizeMb = [Math]::Round($exeFile.Length / 1MB, 2)
    $exeSha256 = (Get-FileHash -LiteralPath $dstExe -Algorithm SHA256).Hash.ToLowerInvariant()

    $zipFile = Get-Item -LiteralPath $dstZip
    $zipSizeMb = [Math]::Round($zipFile.Length / 1MB, 2)
    $zipSha256 = (Get-FileHash -LiteralPath $dstZip -Algorithm SHA256).Hash.ToLowerInvariant()
    $utf8NoBom = [System.Text.UTF8Encoding]::new($false)
    [System.IO.File]::WriteAllText($dstZipSha, "$zipSha256  $zipName`n", $utf8NoBom)

    Write-Output "EXE: $dstExe ($($exeFile.Length) bytes, $exeSizeMb MiB)"
    Write-Output "EXE SHA-256: $exeSha256"
    Write-Output "ZIP: $dstZip ($($zipFile.Length) bytes, $zipSizeMb MiB)"
    Write-Output "ZIP SHA-256: $zipSha256"
    Write-Output "SHA256 file: $dstZipSha"
}
finally {
    if ((Get-Location).Path -ne $oldLocation.Path) { Pop-Location }
}
