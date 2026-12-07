param([Parameter(Mandatory)][string]$Destination)

$ErrorActionPreference = 'Stop'
$destination = (Resolve-Path -LiteralPath $Destination).Path
$project = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$downloads = (New-Item -ItemType Directory -Force (Join-Path $project '.local/engine-downloads')).FullName

function Get-VerifiedArchive($Name, $Hash, [string[]]$Urls) {
    $archive = Join-Path $downloads $Name
    if ((Test-Path -LiteralPath $archive) -and (Get-FileHash -LiteralPath $archive).Hash -eq $Hash) {
        return $archive
    }
    $partial = "$archive.$([guid]::NewGuid().ToString('N')).part"
    try {
        foreach ($url in $Urls) {
            & curl.exe --fail --location --silent --show-error --retry 2 --max-time 300 $url --output $partial
            if ($LASTEXITCODE -eq 0 -and (Get-FileHash -LiteralPath $partial).Hash -eq $Hash) {
                Move-Item -LiteralPath $partial -Destination $archive -Force
                return $archive
            }
        }
        throw "Could not download $Name with the expected SHA-256."
    } finally {
        if (Test-Path -LiteralPath $partial) {
            Remove-Item -LiteralPath $partial
        }
    }
}

function Remove-OfficeEditingResources([string]$Office) {
    # Headless conversion does not use the editor's toolbar icon themes.
    # Keep the default Windows theme and its dark and SVG variants.
    Get-ChildItem -LiteralPath (Join-Path $Office 'share/config') -File -Filter 'images_*.zip' |
        Where-Object Name -NotMatch '^images_colibre(?:_dark)?(?:_svg)?\.zip$' |
        ForEach-Object { Remove-Item -LiteralPath $_.FullName }

    $resources = Join-Path $Office 'program/resource'
    $catalogs = Get-ChildItem -LiteralPath $resources -Directory |
        Where-Object Name -NotMatch '^(en|ru)([_-]|$)' |
        Get-ChildItem -Recurse -File -Filter '*.mo'
    foreach ($catalog in $catalogs) {
        Remove-Item -LiteralPath $catalog.FullName
    }

    $extensions = Join-Path $Office 'share/extensions'
    foreach ($extension in (Get-ChildItem -LiteralPath $extensions -Directory -Filter 'dict-*')) {
        $config = Join-Path $extension.FullName 'dictionaries.xcu'
        if (!(Test-Path -LiteralPath $config -PathType Leaf)) { continue }
        $registry = [xml]::new()
        $registry.PreserveWhitespace = $true
        $registry.Load($config)
        $namespaces = [System.Xml.XmlNamespaceManager]::new($registry.NameTable)
        $namespaces.AddNamespace('oor', 'http://openoffice.org/2001/registry')
        $thesauri = @($registry.SelectNodes(
            "//node[prop[@oor:name='Format']/value='DICT_THES']", $namespaces
        ))
        if (!$thesauri.Count) { continue }

        $files = foreach ($entry in $thesauri) {
            $locations = $entry.SelectSingleNode("prop[@oor:name='Locations']/value", $namespaces)
            foreach ($location in ($locations.InnerText -split '\s+')) {
                if ($location -notmatch '^%origin%/([a-zA-Z0-9_-]+\.(?:dat|idx))$') {
                    throw "Unexpected thesaurus location in $config"
                }
                $Matches[1]
                if ($Matches[1].EndsWith('.dat')) {
                    [IO.Path]::ChangeExtension($Matches[1], '.idx')
                }
            }
            $null = $entry.ParentNode.RemoveChild($entry)
        }
        $registry.Save($config)
        foreach ($file in ($files | Sort-Object -Unique)) {
            $path = Join-Path $extension.FullName $file
            if (Test-Path -LiteralPath $path -PathType Leaf) {
                Remove-Item -LiteralPath $path
            }
        }
    }

    $helpPath = Join-Path $Office 'help'
    $help = Get-Item -LiteralPath $helpPath
    if ($help.FullName -ne $helpPath -or ($help.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw "Unexpected LibreOffice help folder: $helpPath"
    }
    Remove-Item -LiteralPath $help.FullName -Recurse -Force
}

$officeName = 'LibreOffice_26.8.3.1_Win_x86-64.msi'
$office = Get-VerifiedArchive $officeName '0e6918c273eabbdbbd800ee0dacbbf130a14c13c2e4cec861b06dd59e015bf94' @(
    "https://downloadarchive.documentfoundation.org/libreoffice/old/26.8.3.1/win/x86_64/$officeName"
    'https://download.documentfoundation.org/libreoffice/stable/26.8.3/win/x86_64/LibreOffice_26.8.3_Win_x86-64.msi'
)
$pandocName = 'pandoc-3.14-windows-x86_64.zip'
$pandoc = Get-VerifiedArchive $pandocName '0144b96e8c7b023fd382ec5ef5bdc475e873f1019d6fa72502492df2c9a94a3b' @(
    "https://github.com/jgm/pandoc/releases/download/3.14/$pandocName"
)
$ffmpegName = 'ffmpeg-9.1-essentials_build.zip'
$ffmpeg = Get-VerifiedArchive $ffmpegName 'b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd' @(
    "https://github.com/GyanD/codexffmpeg/releases/download/9.1/$ffmpegName"
)

$engines = (New-Item -ItemType Directory (Join-Path $destination 'engines')).FullName
$officeOut = (New-Item -ItemType Directory (Join-Path $engines 'libreoffice')).FullName
Write-Output 'Extracting verified LibreOffice files...'
$msi = Start-Process -FilePath (Join-Path $env:SystemRoot 'System32/msiexec.exe') -ArgumentList @(
    '/a', ('"{0}"' -f $office), '/qn', '/norestart', ('TARGETDIR="{0}"' -f $officeOut)
) -WindowStyle Hidden -Wait -PassThru
if ($msi.ExitCode -ne 0) {
    throw "LibreOffice extraction failed with Windows Installer error $($msi.ExitCode)."
}
Remove-Item -LiteralPath (Join-Path $officeOut $officeName)
Remove-OfficeEditingResources $officeOut

Write-Output 'Extracting verified Pandoc and FFmpeg files...'
$pandocOut = (New-Item -ItemType Directory (Join-Path $engines 'pandoc')).FullName
& tar.exe -xf $pandoc -C $pandocOut --strip-components 1 'pandoc-3.14/pandoc.exe' 'pandoc-3.14/COPYING.rtf' 'pandoc-3.14/COPYRIGHT.txt'
if ($LASTEXITCODE -ne 0) { throw 'Pandoc extraction failed.' }

$ffmpegOut = (New-Item -ItemType Directory (Join-Path $engines 'ffmpeg')).FullName
$ffmpegRoot = 'ffmpeg-9.1-essentials_build'
& tar.exe -xf $ffmpeg -C $ffmpegOut --strip-components 1 "$ffmpegRoot/bin/ffmpeg.exe" "$ffmpegRoot/bin/ffprobe.exe" "$ffmpegRoot/LICENSE"
if ($LASTEXITCODE -ne 0) { throw 'FFmpeg extraction failed.' }

foreach ($file in @(
    'libreoffice/program/soffice.com', 'libreoffice/program/soffice.bin',
    'libreoffice/program/fundamental.ini', 'libreoffice/share/registry/main.xcd',
    'libreoffice/license.txt', 'libreoffice/NOTICE',
    'pandoc/pandoc.exe', 'pandoc/COPYING.rtf', 'pandoc/COPYRIGHT.txt',
    'ffmpeg/bin/ffmpeg.exe', 'ffmpeg/bin/ffprobe.exe', 'ffmpeg/LICENSE'
)) {
    if (!(Test-Path -LiteralPath (Join-Path $engines $file) -PathType Leaf)) {
        throw "Missing release resource: $file"
    }
}
