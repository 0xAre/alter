# ALTER Installer — Windows x64
#
# Install versi terbaru:
#   irm https://raw.githubusercontent.com/0xAre/alter/main/install.ps1 | iex
#
# Install versi tertentu (irm | iex tidak bisa meneruskan parameter,
# jadi gunakan pola "& { ... } -Version" berikut):
#   iex "& { $(irm https://raw.githubusercontent.com/0xAre/alter/main/install.ps1) } -Version v0.4.0"

param(
    [string]$Version = "latest"
)

$ErrorActionPreference = "Stop"

$repo       = "0xAre/alter"
$installDir = "$env:LOCALAPPDATA\Programs\alter"
$binary     = "alter.exe"

function Write-Step { param($msg) Write-Host ("  >> " + $msg) -ForegroundColor Cyan }
function Write-Ok   { param($msg) Write-Host ("  OK " + $msg) -ForegroundColor Green }
function Write-Warn { param($msg) Write-Host ("  !! " + $msg) -ForegroundColor Yellow }
function Write-Err  { param($msg) Write-Host ("  ERROR: " + $msg) -ForegroundColor Red; exit 1 }

Write-Host ""
Write-Host "  ALTER Installer" -ForegroundColor White
Write-Host "  ==============================" -ForegroundColor DarkGray
Write-Host ""

# Ambil release via GitHub API (public) — "latest" atau versi spesifik (mis. v0.4.0)
if ($Version -eq "latest") {
    Write-Step "Mengecek release terbaru..."
    $releaseUrl = "https://api.github.com/repos/$repo/releases/latest"
} else {
    Write-Step "Mengecek release $Version..."
    $releaseUrl = "https://api.github.com/repos/$repo/releases/tags/$Version"
}

try {
    $release = Invoke-RestMethod -Uri $releaseUrl -UseBasicParsing
} catch {
    if ($Version -ne "latest") {
        Write-Err "Release '$Version' tidak ditemukan. Cek daftar versi: https://github.com/$repo/releases"
    }
    Write-Err "Gagal akses GitHub API. Cek koneksi internet: $_"
}

$version = $release.tag_name
Write-Ok "Versi: $version"

# Cari asset Windows .exe
$asset = $release.assets | Where-Object { $_.name -like "*windows*x86_64*.exe" }
if (-not $asset) {
    $asset = $release.assets | Where-Object { $_.name -like "*windows*msvc*.exe" } | Select-Object -First 1
}
if (-not $asset) {
    $asset = $release.assets | Where-Object { $_.name -like "*.exe" } | Select-Object -First 1
}
if (-not $asset) {
    Write-Err "Tidak ada binary .exe di release $version. Assets: $($release.assets.name -join ', ')"
}

$sizeMB = [math]::Round($asset.size / 1MB, 1)
Write-Step ("Download " + $asset.name + " (" + $sizeMB + " MB)...")

# Buat folder install
New-Item -ItemType Directory -Force -Path $installDir | Out-Null
$destPath = Join-Path $installDir $binary

# Download langsung dari GitHub Releases
$tmp = Join-Path $env:TEMP $asset.name
try {
    Invoke-WebRequest -Uri $asset.browser_download_url -OutFile $tmp -UseBasicParsing
} catch {
    Write-Err "Download gagal: $_"
}

if (-not (Test-Path $tmp)) {
    Write-Err "Download gagal — file tidak ditemukan."
}

Move-Item $tmp $destPath -Force
Write-Ok "Installed: $destPath"

# Tambah ke PATH user (tidak butuh admin)
$userPath = [Environment]::GetEnvironmentVariable("PATH", "User")
if (-not $userPath) { $userPath = "" }
if ($userPath -notlike "*$installDir*") {
    [Environment]::SetEnvironmentVariable("PATH", "$userPath;$installDir", "User")
    Write-Ok "PATH diperbarui."
} else {
    Write-Warn "PATH sudah ada, tidak diubah."
}

Write-Host ""
Write-Host "  Selesai! Buka terminal baru lalu ketik: alter" -ForegroundColor Green
Write-Host ""
