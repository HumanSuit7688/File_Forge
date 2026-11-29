param([switch]$QaProfile)

$ErrorActionPreference = 'Stop'
$project = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
Push-Location -LiteralPath $project
try {
    & (Join-Path $PSScriptRoot 'prepare-pdf-engines.ps1')
    & node scripts/prepare-release-notices.mjs
    if ($LASTEXITCODE -ne 0) { throw 'Third-party notice generation failed.' }
    $file = Join-Path $project '.local/release/tauri-release.json'
    $config = @{
        bundle = @{
            resources = @{
                '../.local/pdf-engines/' = 'pdf-engines/'
                '../.local/release/THIRD-PARTY-NOTICES.txt' = 'licenses/THIRD-PARTY-NOTICES.txt'
            }
        }
    }
    if ($QaProfile) {
        $config.productName = 'FileForge QA'
        $config.identifier = 'app.fileforge.release-check'
        $file = Join-Path $project '.local/release/tauri-qa.json'
    }
    $config | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $file -Encoding ascii
    & npm.cmd run tauri build -- --config $file
    if ($LASTEXITCODE -ne 0) { throw 'Windows release bundle failed.' }
} finally {
    Pop-Location
}
