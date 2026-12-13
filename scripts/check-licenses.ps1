[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$repoRoot = Split-Path -Parent $PSScriptRoot
Push-Location $repoRoot
try {
    $metadataArgs = @('metadata', '--locked', '--filter-platform', 'x86_64-pc-windows-msvc', '--format-version', '1')
    $metadataJson = (& cargo @metadataArgs --offline 2>$null | Out-String)
    if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace($metadataJson)) {
        Write-Host 'Offline Cargo metadata unavailable; resolving metadata with Cargo network access.'
        $metadataJson = (& cargo @metadataArgs | Out-String)
        if ($LASTEXITCODE -ne 0) { throw 'cargo metadata failed.' }
    }
    $metadata = $metadataJson | ConvertFrom-Json
    $resolvedIds = @{}
    foreach ($node in $metadata.resolve.nodes) { $resolvedIds[$node.id] = $true }
    $packages = @($metadata.packages | Where-Object { $resolvedIds.ContainsKey($_.id) } | Sort-Object name, version)
    $missing = @($packages | Where-Object { [string]::IsNullOrWhiteSpace($_.license) })
    $restricted = @($packages | Where-Object { $_.license -match '(?i)(GPL|AGPL|SSPL|WTFPL)' })
    $uniqueLicenses = @($packages | ForEach-Object { if ($_.license) { $_.license } else { '(missing)' } } | Sort-Object -Unique)

    Write-Output "Windows target packages: $($packages.Count)"
    Write-Output 'Unique license expressions:'
    $uniqueLicenses | ForEach-Object { Write-Output "  $_" }
    Write-Output "GPL/AGPL/SSPL/WTFPL packages: $($restricted.Count)"
    Write-Output "Packages with missing license metadata: $($missing.Count)"
    if ($restricted.Count -gt 0) {
        $restricted | ForEach-Object { Write-Output "RESTRICTED: $($_.name) $($_.version) [$($_.license)]" }
    }
    if ($missing.Count -gt 0) {
        $missing | ForEach-Object { Write-Output "MISSING LICENSE: $($_.name) $($_.version)" }
    }
    if ($restricted.Count -gt 0 -or $missing.Count -gt 0) { exit 1 }
}
finally { Pop-Location }
