#!/usr/bin/env bash
#
# ALTER Installer — Linux/macOS
#
# Install versi terbaru:
#   curl -fsSL https://raw.githubusercontent.com/0xAre/alter/main/install.sh | bash
#
# Install versi tertentu ("curl | bash" tidak bisa meneruskan argumen
# langsung — argumen setelah nama skrip akan "hilang" ditelan oleh pipe,
# jadi dibutuhkan idiom standar "bash -s --" berikut untuk meneruskannya
# ke $1, $2, dst di dalam skrip yang dieksekusi lewat stdin):
#   curl -fsSL https://raw.githubusercontent.com/0xAre/alter/main/install.sh | bash -s -- v0.4.0
#
# Juga bisa dijalankan langsung setelah clone/download:
#   ./install.sh            # versi terbaru
#   ./install.sh v0.4.0     # versi spesifik

set -euo pipefail

repo="0xAre/alter"
version="${1:-latest}"
install_dir="$HOME/.local/bin"
binary_name="alter"

# --- Helper pesan status (warna ANSI hanya kalau output ke TTY) ---------
if [ -t 1 ]; then
    c_cyan="\033[0;36m"; c_green="\033[0;32m"; c_yellow="\033[0;33m"; c_red="\033[0;31m"; c_white="\033[1;37m"; c_gray="\033[0;90m"; c_reset="\033[0m"
else
    c_cyan=""; c_green=""; c_yellow=""; c_red=""; c_white=""; c_gray=""; c_reset=""
fi

write_step() { printf "%b  >> %s%b\n" "$c_cyan" "$1" "$c_reset"; }
write_ok()   { printf "%b  OK %s%b\n" "$c_green" "$1" "$c_reset"; }
write_warn() { printf "%b  !! %s%b\n" "$c_yellow" "$1" "$c_reset"; }
write_err()  { printf "%b  ERROR: %s%b\n" "$c_red" "$1" "$c_reset" >&2; exit 1; }

printf "\n"
printf "%b  ALTER Installer%b\n" "$c_white" "$c_reset"
printf "%b  ==============================%b\n" "$c_gray" "$c_reset"
printf "\n"

# --- Deteksi platform ------------------------------------------------------
# Hanya 3 target yang dibuild di release.yml: windows-msvc (.exe, ditangani
# install.ps1), linux-gnu x86_64, dan macOS Apple Silicon (aarch64). Skrip
# ini menutup 2 target Unix tersebut. Kalau platform tidak cocok salah satu,
# GAGAL secara eksplisit alih-alih menebak/mendownload binary arsitektur salah.
os_name="$(uname -s)"
arch_name="$(uname -m)"

case "$os_name" in
    Linux)
        case "$arch_name" in
            x86_64) target="x86_64-unknown-linux-gnu" ;;
            *) target="" ;;
        esac
        ;;
    Darwin)
        case "$arch_name" in
            arm64|aarch64) target="aarch64-apple-darwin" ;;
            *) target="" ;;
        esac
        ;;
    *)
        target=""
        ;;
esac

if [ -z "$target" ]; then
    write_err "Platform tidak didukung: $os_name $arch_name.
  Platform yang didukung oleh installer ini:
    - Linux x86_64   (target: x86_64-unknown-linux-gnu)
    - macOS Apple Silicon (target: aarch64-apple-darwin)
  Untuk platform lain (mis. macOS Intel, Linux ARM), build dari source:
    cargo build --release"
fi

# --- Ambil release via GitHub API (public) — "latest" atau tag spesifik ---
if [ "$version" = "latest" ]; then
    write_step "Mengecek release terbaru..."
    release_url="https://api.github.com/repos/$repo/releases/latest"
else
    write_step "Mengecek release $version..."
    release_url="https://api.github.com/repos/$repo/releases/tags/$version"
fi

http_status_file="$(mktemp)"
release_json_file="$(mktemp)"
trap 'rm -f "$http_status_file" "$release_json_file"' EXIT

http_code="$(curl -fsSL -w '%{http_code}' -o "$release_json_file" "$release_url" 2>"$http_status_file" || true)"

if [ -z "$http_code" ] || [ "$http_code" != "200" ]; then
    if [ "$version" != "latest" ]; then
        write_err "Release '$version' tidak ditemukan. Cek daftar versi: https://github.com/$repo/releases"
    fi
    write_err "Gagal akses GitHub API. Cek koneksi internet."
fi

release_json="$(cat "$release_json_file")"

# --- Parsing JSON: pakai jq kalau tersedia, fallback grep/sed kalau tidak --
# Proyek ini menghindari dependency baru kalau bisa. jq tidak selalu
# terpasang default di semua distro/macOS, jadi jq dipakai HANYA sebagai
# jalur cepat opsional; fallback grep/sed di bawah menjamin skrip tetap
# jalan di sistem minimal tanpa jq (mis. macOS base tanpa Homebrew).
#
# PENTING: respons GitHub API TIDAK dijamin satu baris — pada praktiknya
# ia pretty-printed multi-baris dengan spasi setelah ':' (mis. '"name": "x"',
# bukan '"name":"x"'). Fallback di bawah karenanya (1) meratakan newline jadi
# spasi dulu supaya pola per-objek tidak putus di tengah baris, dan (2) semua
# pola tolerant terhadap spasi opsional di sekitar ':'.
have_jq=0
if command -v jq >/dev/null 2>&1; then
    have_jq=1
fi

flat_json="$(printf '%s' "$release_json" | tr '\n' ' ')"

if [ "$have_jq" -eq 1 ]; then
    tag_name="$(printf '%s' "$release_json" | jq -r '.tag_name // empty')"
else
    # "|| true" mencegah grep exit 1 (tidak ketemu) menghentikan skrip lewat
    # "set -e"/"pipefail" — kegagalan match ditangani secara eksplisit di
    # bawah lewat cek "-z", bukan dibiarkan meledak di sini.
    tag_name="$(printf '%s' "$flat_json" | grep -o '"tag_name"[[:space:]]*:[[:space:]]*"[^"]*"' | head -1 | sed -E 's/.*:[[:space:]]*"([^"]*)"/\1/' || true)"
fi

if [ -z "$tag_name" ]; then
    if [ "$version" != "latest" ]; then
        write_err "Release '$version' tidak ditemukan. Cek daftar versi: https://github.com/$repo/releases"
    fi
    write_err "Gagal akses GitHub API. Cek koneksi internet."
fi

write_ok "Versi: $tag_name"

# --- Cari asset yang cocok dengan target platform --------------------------
# Nama asset yang diharapkan PERSIS "alter-<target>" (release.yml build Linux/
# macOS tanpa ekstensi apa pun). Match EXACT, bukan substring/contains — sejak
# release.yml juga mengunggah "alter-<target>.sha256" per-target sebagai
# asset terpisah, "contains" akan cocok ke KEDUANYA (binary dan checksum-nya)
# dan bisa salah pilih file checksum sebagai "binary" untuk didownload.
expected_asset="alter-$target"
if [ "$have_jq" -eq 1 ]; then
    asset_name="$(printf '%s' "$release_json" | jq -r --arg t "$expected_asset" '[.assets[] | select(.name == $t)][0].name // empty')"
    asset_url="$(printf '%s' "$release_json" | jq -r --arg t "$expected_asset" '[.assets[] | select(.name == $t)][0].browser_download_url // empty')"
    asset_size="$(printf '%s' "$release_json" | jq -r --arg t "$expected_asset" '[.assets[] | select(.name == $t)][0].size // empty')"
    all_asset_names="$(printf '%s' "$release_json" | jq -r '[.assets[].name] | join(", ")')"
else
    # Isolasi dulu ke dalam array "assets" saja, diapit oleh kunci "assets":[
    # di awal dan kunci stabil "tarball_url" yang SELALU langsung mengikuti
    # array assets di skema resmi GitHub Releases API. Ini penting supaya
    # field "name" milik release itu sendiri (judul release, bisa berisi
    # apa saja) dan field "body" (changelog bebas format, bisa berisi koma/
    # kurung kurawal apa saja) tidak ikut tertangkap atau merusak parsing.
    assets_json="$(printf '%s' "$flat_json" | sed -E 's/.*"assets"[[:space:]]*:[[:space:]]*(\[.*\])[[:space:]]*,[[:space:]]*"tarball_url".*/\1/')"

    # Pisah jadi satu objek asset per baris dengan menyisipkan newline
    # sebelum setiap '{"url"' (setiap objek asset di array ini selalu diawali
    # field "url" miliknya sendiri — beda dari "url" milik sub-objek
    # "uploader" di dalamnya, yang selalu didahului ',' bukan '{').
    assets_block="$(printf '%s' "$assets_json" | sed -E 's/\{[[:space:]]*"url"/\n{"url"/g')"

    # Match EXACT nama asset (anchor '"' di kedua ujung, tanpa wildcard di
    # sekitar $expected_asset) — alasan sama seperti cabang jq di atas: cegah
    # "alter-<target>.sha256" ikut cocok hanya karena mengandung substring
    # nama target. "|| true": grep tidak ketemu match itu wajar di sini
    # (target tidak tersedia di release) — jangan biarkan "set -e"/pipefail
    # menghentikan skrip sebelum sampai ke pesan error kustom di bawah.
    asset_obj="$(printf '%s' "$assets_block" | grep "\"name\"[[:space:]]*:[[:space:]]*\"${expected_asset}\"" | head -1 || true)"

    asset_name="$(printf '%s' "$asset_obj" | grep -o '"name"[[:space:]]*:[[:space:]]*"[^"]*"' | head -1 | sed -E 's/.*:[[:space:]]*"([^"]*)"/\1/' || true)"
    asset_url="$(printf '%s' "$asset_obj" | grep -o '"browser_download_url"[[:space:]]*:[[:space:]]*"[^"]*"' | head -1 | sed -E 's/.*:[[:space:]]*"([^"]*)"/\1/' || true)"
    asset_size="$(printf '%s' "$asset_obj" | grep -o '"size"[[:space:]]*:[[:space:]]*[0-9]*' | head -1 | sed -E 's/.*:[[:space:]]*([0-9]*)/\1/' || true)"

    all_asset_names="$(printf '%s' "$assets_block" | grep -o '"name"[[:space:]]*:[[:space:]]*"[^"]*"' | sed -E 's/.*:[[:space:]]*"([^"]*)"/\1/' | tr '\n' ',' | sed -E 's/,/, /g; s/, $//' || true)"
fi

if [ -z "$asset_name" ] || [ -z "$asset_url" ]; then
    write_err "Tidak ada binary untuk target '$target' di release $tag_name. Assets: $all_asset_names"
fi

if [ -n "${asset_size:-}" ] && [ "$asset_size" -gt 0 ] 2>/dev/null; then
    size_mb="$(awk -v b="$asset_size" 'BEGIN { printf "%.1f", b / 1048576 }')"
    write_step "Download $asset_name (${size_mb} MB)..."
else
    write_step "Download $asset_name..."
fi

# --- Buat folder install ----------------------------------------------------
mkdir -p "$install_dir"
dest_path="$install_dir/$binary_name"

# --- Download langsung dari GitHub Releases --------------------------------
tmp_file="$(mktemp)"
trap 'rm -f "$http_status_file" "$release_json_file" "$tmp_file"' EXIT

if ! curl -fsSL -o "$tmp_file" "$asset_url"; then
    write_err "Download gagal."
fi

if [ ! -s "$tmp_file" ]; then
    write_err "Download gagal — file tidak ditemukan atau kosong."
fi

mv -f "$tmp_file" "$dest_path"

# Binary Unix butuh execute bit — beda dari .exe Windows yang tidak perlu
# ini. Lupa langkah ini berarti instalasi gagal total saat user coba jalankan.
chmod +x "$dest_path"

write_ok "Installed: $dest_path"

# --- Cek PATH ----------------------------------------------------------------
# SENGAJA beda dari install.ps1: versi Windows aman auto-modify registry
# User PATH (scope-nya per-user, tidak menyentuh file config personal apa
# pun). Di Unix, "PATH" biasanya diset lewat file rc shell pribadi user
# (.bashrc/.zshrc/.profile/dst) yang sering sudah dikustomisasi berat oleh
# tool lain (oh-my-zsh, pyenv, nvm, dst). Auto-edit file itu diam-diam
# berisiko merusak setup user atau duplikasi entri PATH tiap kali skrip ini
# dijalankan ulang. Mengikuti pola resmi rustup-init: cetak instruksi
# manual yang jelas, biarkan user yang menambahkannya sendiri.
path_updated=0
case ":$PATH:" in
    *":$install_dir:"*)
        path_updated=1
        ;;
esac

printf "\n"
if [ "$path_updated" -eq 1 ]; then
    write_ok "PATH sudah ada, tidak diubah."
    printf "\n"
    printf "%b  Selesai! Buka terminal baru lalu ketik: alter%b\n" "$c_green" "$c_reset"
else
    write_warn "$install_dir belum ada di PATH."
    printf "\n"
    printf "%b  Tambahkan baris berikut ke shell rc kamu (~/.bashrc, ~/.zshrc, dst),%b\n" "$c_yellow" "$c_reset"
    printf "%b  lalu buka terminal baru:%b\n" "$c_yellow" "$c_reset"
    printf "\n"
    printf "      export PATH=\"\$HOME/.local/bin:\$PATH\"\n"
    printf "\n"
    printf "%b  Setelah itu, ketik: alter%b\n" "$c_green" "$c_reset"
fi
printf "\n"
