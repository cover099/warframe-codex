# Vendor a portable Tesseract for the Windows bundle.
#
# Windows has no package manager to depend on, and "install Tesseract first" is exactly the extra
# step the installer exists to remove -- so the engine ships inside it. The UB-Mannheim build is
# upstream's only maintained Windows binary; its installer is NSIS, so 7-Zip extracts the payload
# without running it. Tesseract is Apache-2.0 and Leptonica is BSD-2-Clause, both compatible with
# this project's GPL-3.0-only, and both are credited in THIRD_PARTY_NOTICES.md.
#
# Only what the OCR path actually calls is kept: the executable, the DLLs beside it, and English
# training data. The full install is ~600 MB of language packs the reward reader never opens.
#
# The version is pinned to one that exists: UB-Mannheim serves a flat directory and prunes it, so a
# version that was current when this was written is not necessarily still downloadable. 5.5.0 was
# named here and 404s; check https://digi.bib.uni-mannheim.de/tesseract/ before bumping, because
# the failure lands in the release build rather than in CI.
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'download-with-retry.ps1')


$version = '5.4.0.20240606'
$url = "https://digi.bib.uni-mannheim.de/tesseract/tesseract-ocr-w64-setup-$version.exe"
$root = Split-Path -Parent $PSScriptRoot
$vendor = Join-Path $root 'app/src-tauri/vendor/tesseract'
# `RUNNER_TEMP` exists only on GitHub's runners; a local build uses the user's temp folder.
$temp = if ($env:RUNNER_TEMP) { $env:RUNNER_TEMP } else { [System.IO.Path]::GetTempPath() }
$staging = Join-Path $temp 'tesseract-extract'

if (Test-Path (Join-Path $vendor 'tesseract.exe')) {
  Write-Host 'tesseract already vendored'
  exit 0
}

# GitHub's runners have 7z on PATH; a local machine usually has 7-Zip installed but not on PATH.
$sevenZip = (Get-Command 7z -ErrorAction SilentlyContinue).Source
if (-not $sevenZip) {
  $candidate = Join-Path $env:ProgramFiles '7-Zip/7z.exe'
  if (Test-Path $candidate) { $sevenZip = $candidate }
  else { throw '7-Zip is required to unpack Tesseract: install it from https://7-zip.org' }
}

$installer = Join-Path $temp 'tesseract-setup.exe'
Invoke-DownloadWithRetry -Uri $url -OutFile $installer
Remove-Item -Recurse -Force $staging -ErrorAction SilentlyContinue
& $sevenZip x $installer "-o$staging" | Out-Null

New-Item -ItemType Directory -Force -Path $vendor | Out-Null
Copy-Item (Join-Path $staging 'tesseract.exe') $vendor
Copy-Item (Join-Path $staging '*.dll') $vendor
Copy-Item (Join-Path $staging 'tessdata/eng.traineddata') $vendor
Copy-Item (Join-Path $staging 'tessdata/osd.traineddata') $vendor

# A missing DLL turns every reward read into "tesseract is not available" at the one moment the
# player is watching, so the bundle is proven to run here rather than on their machine.
$probe = & (Join-Path $vendor 'tesseract.exe') --tessdata-dir $vendor --version
if ($LASTEXITCODE -ne 0) { throw 'the vendored tesseract does not run' }
Write-Host $probe
