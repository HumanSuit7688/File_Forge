param([switch]$QaProfile)

$ErrorActionPreference = 'Stop'
$project = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$release = (New-Item -ItemType Directory -Force (Join-Path $project '.local/release')).FullName
$stageName = "bundle-$([guid]::NewGuid().ToString('N'))"
$stage = (New-Item -ItemType Directory (Join-Path $release $stageName)).FullName
Push-Location -LiteralPath $project
try {
    & (Join-Path $PSScriptRoot 'prepare-pdf-engines.ps1')
    & (Join-Path $PSScriptRoot 'prepare-bundled-engines.ps1') -Destination $stage
    & node scripts/prepare-release-notices.mjs
    if ($LASTEXITCODE -ne 0) { throw 'Third-party notice generation failed.' }
    $file = Join-Path $stage 'tauri-release.json'
    $config = @{
        bundle = @{
            windows = @{ nsis = @{ compression = 'zlib' } }
            resources = @{
                '../.local/pdf-engines/' = 'pdf-engines/'
                '../.local/release/THIRD-PARTY-NOTICES.txt' = 'licenses/THIRD-PARTY-NOTICES.txt'
                "../.local/release/$stageName/engines/" = 'engines/'
            }
        }
    }
    if ($QaProfile) {
        $config.productName = 'FileForge QA'
        $config.identifier = 'app.fileforge.release-check'
    }
    $config | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $file -Encoding ascii
    & npm.cmd run tauri build -- --config $file
    if ($LASTEXITCODE -ne 0) { throw 'Windows release bundle failed.' }
} finally {
    Pop-Location
    $resolvedStage = Get-Item -LiteralPath $stage
    if ($resolvedStage.FullName -eq (Join-Path $release $stageName) -and
        !($resolvedStage.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        Remove-Item -LiteralPath $resolvedStage.FullName -Recurse -Force
    }
}
