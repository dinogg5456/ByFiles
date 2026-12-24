# Downloads the third-party programs that are not stored in git, at fixed versions and checked by hash.
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$root = Split-Path $PSScriptRoot -Parent
$temp = Join-Path ([IO.Path]::GetTempPath()) "byfiles-vendor-$PID"

function Get-Checked($Url, $Sha256, $Name) {
    $file = Join-Path $temp $Name
    Write-Host "Downloading $Name"
    & curl.exe -sSfL --retry 3 -o $file $Url
    if ($LASTEXITCODE -ne 0) { throw "Download failed: $Url" }
    if ((Get-FileHash $file -Algorithm SHA256).Hash -ne $Sha256) { throw "Wrong hash: $Name" }
    $file
}

function Test-Ready($Path, $Sha256) {
    (Test-Path $Path) -and ((Get-FileHash $Path -Algorithm SHA256).Hash -eq $Sha256)
}

$pdfium = Join-Path $root 'vendor\pdfium'
$ffmpeg = Join-Path $root 'vendor\ffmpeg'
New-Item -ItemType Directory -Force $temp, $pdfium, $ffmpeg | Out-Null
try {
    if (-not (Test-Ready "$pdfium\pdfium.dll" '11d98455fb929224ae006ee7ff4166acd8e251a76bd258938e8baf8a4458d710')) {
        $file = Get-Checked 'https://github.com/bblanchon/pdfium-binaries/releases/download/chromium/8218/pdfium-win-x64.tgz' `
            'b2618ee0062c49b784d42457f8ec9a7fa600f2068f3a3da29abed81966eae6ec' 'pdfium.tgz'
        & "$env:SystemRoot\System32\tar.exe" -xf $file -C $temp bin/pdfium.dll LICENSE
        if ($LASTEXITCODE -ne 0) { throw 'Could not extract PDFium' }
        Copy-Item "$temp\bin\pdfium.dll", "$temp\LICENSE" $pdfium -Force
    }
    if (-not ((Test-Ready "$ffmpeg\ffmpeg.exe" '589e50b766d251afdf181dd664d40bd94407e200b019989fd7468c7d118a28d0') -and
              (Test-Ready "$ffmpeg\ffprobe.exe" '02264dfa4f56baaa31e443ece8aa16d397f6b008200e7fd184d22b9009e75fd3'))) {
        $file = Get-Checked 'https://github.com/GyanD/codexffmpeg/releases/download/9.0.2/ffmpeg-9.0.2-full_build.zip' `
            '759d0a9831c436a0eb331ad36f236c06cb04aaa0005da46571f0e9d3d9206f6b' 'ffmpeg.zip'
        & "$env:SystemRoot\System32\tar.exe" -xf $file -C $temp '*/bin/ffmpeg.exe' '*/bin/ffprobe.exe'
        if ($LASTEXITCODE -ne 0) { throw 'Could not extract FFmpeg' }
        Get-ChildItem $temp -Recurse -Include ffmpeg.exe, ffprobe.exe | Copy-Item -Destination $ffmpeg -Force
    }
} finally {
    Remove-Item $temp -Recurse -Force -ErrorAction SilentlyContinue
}
Write-Host 'vendor is ready'
