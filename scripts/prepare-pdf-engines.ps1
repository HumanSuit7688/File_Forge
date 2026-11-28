$ErrorActionPreference = 'Stop'

$project = (Resolve-Path (Join-Path $PSScriptRoot '..')).Path
$local = Join-Path $project '.local'
$downloads = (New-Item -ItemType Directory -Force (Join-Path $local 'pdf-downloads')).FullName
$components = (New-Item -ItemType Directory -Force (Join-Path $local 'pdf-engines')).FullName

function Get-VerifiedArchive($Name, $Url, $Hash) {
    $archive = Join-Path $downloads $Name
    if (!(Test-Path -LiteralPath $archive) -or (Get-FileHash -LiteralPath $archive).Hash -ne $Hash) {
        & curl.exe --fail --location --silent --show-error --retry 2 --max-time 180 $Url --output $archive
        if ($LASTEXITCODE -ne 0) { throw "Download failed: $Name" }
    }
    if ((Get-FileHash -LiteralPath $archive).Hash -ne $Hash) { throw "SHA-256 mismatch: $Name" }
    $archive
}

$qpdf = Get-VerifiedArchive 'qpdf.zip' 'https://github.com/qpdf/qpdf/releases/download/v12.4.2/qpdf-12.4.2-msvc64.zip' 'db87077e683630c1217e0e8f9a20a9749d952ab676e881c3689187763a5de25d'
$pdfium = Get-VerifiedArchive 'pdfium.tgz' 'https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F8179/pdfium-win-x64.tgz' '836a77c9053f624839c66010cddea7b675628a36b8831d2330178bb169d241b6'

$qpdfOut = (New-Item -ItemType Directory -Force (Join-Path $components 'qpdf')).FullName
$pdfiumOut = (New-Item -ItemType Directory -Force (Join-Path $components 'pdfium')).FullName
$unpack = Join-Path $downloads 'unpacked'
$unpackedQpdf = (New-Item -ItemType Directory -Force (Join-Path $unpack 'qpdf')).FullName
$unpackedPdfium = (New-Item -ItemType Directory -Force (Join-Path $unpack 'pdfium')).FullName

& tar.exe -xf $qpdf -C $unpackedQpdf 'qpdf-12.4.2-msvc64/bin'
if ($LASTEXITCODE -ne 0) { throw 'qpdf extraction failed' }
& tar.exe -xf $pdfium -C $unpackedPdfium 'bin/pdfium.dll' 'LICENSE' 'licenses' 'VERSION'
if ($LASTEXITCODE -ne 0) { throw 'PDFium extraction failed' }

$qpdfBin = Join-Path $unpackedQpdf 'qpdf-12.4.2-msvc64/bin'
Copy-Item -LiteralPath (Join-Path $qpdfBin 'qpdf.exe') -Destination $qpdfOut -Force
Get-ChildItem -LiteralPath $qpdfBin -Filter '*.dll' -File | Copy-Item -Destination $qpdfOut -Force
foreach ($notice in @('LICENSE.txt','NOTICE.md')) {
    $destination = Join-Path $qpdfOut $notice
    if (!(Test-Path -LiteralPath $destination)) {
        & curl.exe --fail --location --silent --show-error --max-time 30 "https://raw.githubusercontent.com/qpdf/qpdf/v12.4.2/$notice" --output $destination
        if ($LASTEXITCODE -ne 0) { throw "qpdf attribution failed: $notice" }
    }
}
Copy-Item -LiteralPath (Join-Path $unpackedPdfium 'bin/pdfium.dll'),(Join-Path $unpackedPdfium 'LICENSE'),(Join-Path $unpackedPdfium 'VERSION') -Destination $pdfiumOut -Force
Copy-Item -LiteralPath (Join-Path $unpackedPdfium 'licenses') -Destination $pdfiumOut -Recurse -Force

foreach ($profile in @('debug','release')) {
    $target = (New-Item -ItemType Directory -Force (Join-Path $project "src-tauri/target/$profile/pdf-engines")).FullName
    Copy-Item -LiteralPath $qpdfOut,$pdfiumOut -Destination $target -Recurse -Force
}

$config = Join-Path $local 'tauri.pdf.json'
@{ bundle = @{ resources = @{ '../.local/pdf-engines/' = 'pdf-engines/' } } } |
    ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $config -Encoding ascii
Write-Output "PDF components verified. Optional Tauri bundle config: $config"
