param(
    [Parameter(Mandatory)][string]$Baseline,
    [Parameter(Mandatory)][string]$Candidate
)

$ErrorActionPreference = 'Stop'
$project = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$baselineSetup = (Resolve-Path -LiteralPath $Baseline).Path
$candidateSetup = (Resolve-Path -LiteralPath $Candidate).Path
# The QA builds use a separate SQLite profile. Check for existing installs
# because their Explorer keys share the same registry location.
$uninstallRoots = @(
    'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*'
    'HKLM:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*'
    'HKLM:\Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall\*'
)
$installations = Get-ItemProperty $uninstallRoots -ErrorAction SilentlyContinue |
    Where-Object DisplayName -in @('FileForge', 'FileForge QA')
$verbs = @('png', 'jpg', 'jpeg', 'webp') | ForEach-Object {
    "HKCU:\Software\Classes\SystemFileAssociations\.$_\shell\FileForge.Convert"
}
$profile = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) 'app.fileforge.release-check'
if ($installations -or (Get-Process -Name fileforge -ErrorAction SilentlyContinue) -or
    ($verbs | Where-Object { Test-Path -LiteralPath $_ }) -or (Test-Path -LiteralPath $profile)) {
    throw 'Run on a test account with no FileForge installation, running copy, shell keys or QA profile.'
}
if ([IO.Path]::GetFileName($baselineSetup) -notlike 'FileForge QA_0.6.0_*' -or
    [IO.Path]::GetFileName($candidateSetup) -notlike 'FileForge QA_*') {
    throw 'Use installers built with the same isolated FileForge QA identifier.'
}

$local = (New-Item -ItemType Directory -Force (Join-Path $project '.local/release-qa')).FullName
$work = (New-Item -ItemType Directory (Join-Path $local ('acceptance-' + [guid]::NewGuid().ToString('N')))).FullName
$installDir = Join-Path $work 'program'
$fixtures = Join-Path $work 'files'
$exe = Join-Path $installDir 'fileforge.exe'
$uninstaller = Join-Path $installDir 'uninstall.exe'
$hashes = $null
Push-Location -LiteralPath $project
try {
    $legacy = Start-Process -FilePath $baselineSetup -ArgumentList @('/S', "/D=$installDir") -WindowStyle Hidden -Wait -PassThru
    if ($legacy.ExitCode -ne 0 -or !(Test-Path -LiteralPath $exe)) { throw 'Baseline installation failed.' }
    & node tests/native/release.mjs baseline $exe $fixtures
    if ($LASTEXITCODE -ne 0 -or !(Test-Path -LiteralPath (Join-Path $profile 'fileforge.sqlite3'))) {
        throw 'Baseline did not populate the isolated QA profile.'
    }
    $upgraded = Start-Process -FilePath $candidateSetup -ArgumentList @('/S', "/D=$installDir") -WindowStyle Hidden -Wait -PassThru
    if ($upgraded.ExitCode -ne 0 -or !(Test-Path -LiteralPath $exe)) { throw 'Upgrade failed.' }
    & node tests/native/release.mjs upgrade $exe $fixtures
    if ($LASTEXITCODE -ne 0) { throw 'Upgrade acceptance test failed.' }
    foreach ($verb in $verbs) {
        if ((Get-ItemProperty -LiteralPath $verb).MUIVerb -cne 'Добавить в FileForge') {
            throw 'Explorer command was not registered.'
        }
    }
    $hashes = Get-ChildItem -LiteralPath $fixtures -File | Get-FileHash
} finally {
    try {
        if (Test-Path -LiteralPath $uninstaller) {
            $removed = Start-Process -FilePath $uninstaller -ArgumentList '/S' -WindowStyle Hidden -Wait -PassThru
            if ($removed.ExitCode -ne 0 -or (Test-Path -LiteralPath $exe) -or
                ($verbs | Where-Object { Test-Path -LiteralPath $_ })) {
                throw 'Uninstall or Explorer cleanup failed.'
            }
        }
    } finally {
        Pop-Location
    }
}
foreach ($file in $hashes) {
    if ((Get-FileHash -LiteralPath $file.Path).Hash -ne $file.Hash) {
        throw 'Uninstall changed a source or output file.'
    }
}
Write-Output "Upgrade and uninstall passed. QA files: $fixtures"
