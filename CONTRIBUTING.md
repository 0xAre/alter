# Contributing to ALTER

Terima kasih atas minatmu berkontribusi! Dokumen ini menjelaskan cara kerja proyek, standar kode, dan proses kontribusi.

---

## Daftar Isi

- [Code of Conduct](#code-of-conduct)
- [Cara Berkontribusi](#cara-berkontribusi)
- [Setup Lingkungan](#setup-lingkungan)
- [Struktur Proyek](#struktur-proyek)
- [Standar Kode](#standar-kode)
- [Commit Convention](#commit-convention)
- [Proses Pull Request](#proses-pull-request)
- [Security Policy](#security-policy)
- [Arsitektur & Desain](#arsitektur--desain)

---

## Code of Conduct

Proyek ini mengutamakan diskusi teknis yang jelas dan konstruktif. Yang diharapkan:

- Kritik pada **kode**, bukan pada orang
- Penjelasan yang jelas atas setiap keputusan desain
- Kesabaran dalam review — maintainer mungkin tidak merespons langsung

---

## Cara Berkontribusi

### Bug Reports

Buka [Issue](https://github.com/0xAre/alter/issues) dengan:

```
**Versi ALTER:** (output `alter --version`)
**OS & versi Rust:** (output `rustc --version`)
**Langkah reproduksi:**
1. ...
2. ...
**Yang diharapkan terjadi:**
**Yang sebenarnya terjadi:**
**Log/output:**
```

> ⚠️ Untuk **kerentanan keamanan**, jangan buka issue publik. Lihat [Security Policy](#security-policy).

### Feature Requests

Buka Issue dengan label `enhancement`. Sertakan:
- Use case yang jelas — *siapa* yang butuh, dan *mengapa*
- Apakah ini masuk roadmap (lihat `PRD-alter-v0.3.md`)
- Apakah ada trade-off keamanan yang perlu dipertimbangkan

### Pull Requests

Untuk perubahan kecil (typo, dokumentasi, bug fix sederhana): langsung buka PR.

Untuk perubahan besar (arsitektur, protokol, crypto): **buka Issue dulu** untuk diskusi sebelum menulis kode. Ini menghindari PR besar yang harus di-reject karena arah yang berbeda.

---

## Setup Lingkungan

Panduan ini mengasumsikan mesinmu **belum punya Rust, Git, atau toolchain apa pun** untuk ALTER. Ikuti sesuai OS-mu, dari langkah 0.

> Catatan dependensi: ALTER tidak butuh OpenSSL/library native lain — SQLite di-bundle (dikompilasi dari source) dan TLS pakai rustls murni. Yang wajib disiapkan hanya: **Git**, **Rust toolchain**, dan (khusus Windows) **MSVC Build Tools** karena `rustc` di Windows butuh linker C++ dari Microsoft.

### Langkah 1 — Install Git

**Windows:**
```bash
winget install --id Git.Git -e --source winget
```
(Atau unduh installer dari https://git-scm.com/download/win jika `winget` tidak tersedia.)

**macOS:**
```bash
xcode-select --install   # menyediakan git bawaan Apple
# atau via Homebrew:
brew install git
```

**Linux (Debian/Ubuntu):**
```bash
sudo apt update && sudo apt install -y git build-essential pkg-config
```

**Linux (Fedora):**
```bash
sudo dnf install -y git gcc gcc-c++ make pkgconf-pkg-config
```

**Linux (Arch):**
```bash
sudo pacman -Syu --needed git base-devel pkgconf
```

Verifikasi:
```bash
git --version
```

### Langkah 2 — Install Rust (via rustup)

`rustup` adalah installer resmi Rust — mengurus toolchain, update, dan komponen tambahan.

**Windows tambahan (wajib sebelum install Rust):** rustc di Windows butuh MSVC linker.
```bash
winget install --id Microsoft.VisualStudio.2022.BuildTools -e --source winget --override "--quiet --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
```
Setelah selesai, unduh & jalankan installer Rust dari https://rustup.rs (`rustup-init.exe`), atau via `winget`:
```bash
winget install --id Rustlang.Rustup -e --source winget
```
Ikuti wizard `rustup-init` — pilih opsi default (`1) Proceed with installation`). **Restart terminal** setelah selesai agar `PATH` ter-update.

**macOS / Linux:**
```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```
Pilih opsi default (`1) Proceed with installation`), lalu muat ulang shell:
```bash
source "$HOME/.cargo/env"
```

Verifikasi:
```bash
rustc --version    # harus >= 1.89
cargo --version
```

Jika rustc lebih lama dari 1.89 (misalnya dari package manager distro, bukan rustup), update:
```bash
rustup update stable
```

### Langkah 3 — Komponen tambahan Rust

```bash
rustup component add clippy rustfmt
```

### Langkah 4 — Clone & Build ALTER

```bash
git clone https://github.com/0xAre/alter
cd alter

# Debug build (cepat) — build pertama akan lama karena mengompilasi
# semua dependency (termasuk arti-client/Tor dan sqlite bundled) dari source
cargo build

# Run tests
cargo test

# Lint
cargo clippy -- -D warnings

# Format check
cargo fmt --check
```

Jika `cargo build` berhasil tanpa error, environment sudah siap.

### Run Lokal (Testing 2 Instance)

**Terminal 1 (Responder):**
```bash
cargo run -- --listen 9876 --offline
```

**Terminal 2 (Initiator):**
```bash
cargo run -- --dial 127.0.0.1:9876 --offline
```

Kedua instance pakai vault berbeda (`--vault /tmp/a.key` dan `--vault /tmp/b.key`) jika identitas perlu dipisah.

---

## Struktur Proyek

```
alter/
├── src/
│   ├── main.rs              # Entry point: CLI args, bootstrap, spawn TUI
│   ├── error.rs             # Error enum terpusat (ambigu on purpose untuk oracle-safety)
│   │
│   ├── identity/
│   │   ├── keypair.rs       # IdentityKey (Ed25519), NoiseKey (X25519), KeyBundle
│   │   └── vault.rs         # Enkripsi/dekripsi vault: Argon2id + ChaCha20-Poly1305
│   │
│   ├── crypto/
│   │   └── handshake.rs     # HandshakeSession + EncryptedSession (wrapper snow)
│   │
│   ├── contacts/
│   │   └── mod.rs           # Contact struct, invite encode/decode, enkripsi file kontak
│   │
│   ├── session/
│   │   └── mod.rs           # run_session(): state machine Connecting→Handshaking→Active→Closed
│   │
│   ├── transport/
│   │   ├── mod.rs           # establish(): orkestrasi LAN-first → Tor fallback
│   │   ├── frame.rs         # Framing: [2-byte length][payload]
│   │   ├── lan.rs           # mDNS discovery + TCP helper
│   │   └── tor.rs           # TorContext: bootstrap, onion service, connect/accept
│   │
│   └── tui/
│       ├── mod.rs           # App state, event loop, key handlers
│       └── ui.rs            # Rendering (ratatui widgets, stateless)
│
├── PRD-alter-v0.3.md        # Product Requirements Document (spec resmi)
├── Cargo.toml               # Dependencies
└── README.md
```

### Prinsip Desain Antar Modul

- **`transport`** tidak tahu tentang crypto — hanya establish connection
- **`session`** tidak tahu tentang transport internals — hanya dapat stream
- **`crypto`** tidak tahu tentang network — murni wrapping snow
- **`tui`** adalah orchestrator — panggil semua modul lain, tidak ada logic crypto/network langsung

---

## Standar Kode

### Security-First

Semua perubahan yang menyentuh crypto, key material, atau networking **wajib** mempertimbangkan threat model di `PRD-alter-v0.3.md`.

**Aturan wajib:**
```rust
// ✅ Secret key wajib ZeroizeOnDrop
#[derive(ZeroizeOnDrop)]
struct MySecret { key: [u8; 32] }

// ✅ Bersihkan passphrase dengan zeroize, BUKAN clear()
use zeroize::Zeroize;
passphrase.zeroize(); // ✅
passphrase.clear();   // ❌ tidak menimpa memori

// ✅ Error ambigu untuk path kriptografi (cegah oracle attack)
Err(Error::Decryption) // ✅ — sama untuk "passphrase salah" dan "vault rusak"
Err("wrong passphrase") // ❌ — membocorkan informasi

// ✅ Fail closed: jika ada keraguan, tolak koneksi
return Err(Error::IdentityMismatch); // ✅
// ❌ Jangan lanjutkan jika verifikasi gagal
```

### Rust Style

- **Clippy bersih:** `cargo clippy -- -D warnings` harus lulus tanpa peringatan
- **Format:** ikuti `cargo fmt` default (tidak ada kustomisasi `.rustfmt.toml`)
- **Error handling:** gunakan `?` dengan tipe `Error` terpusat, jangan `unwrap()` di production code
- **Async:** tokio runtime, gunakan `tokio::select!` untuk multiplex concurrent operations
- **Komentar:** Indonesia OK untuk komentar internal, English untuk doc comments publik

### Testing

Setiap modul baru wajib punya unit test. Pattern yang diharapkan:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nama_yang_deskriptif() {
        // Arrange
        // Act
        // Assert
    }

    #[tokio::test]
    async fn async_test_dengan_timeout() {
        tokio::time::timeout(
            std::time::Duration::from_secs(5),
            async { /* test body */ }
        ).await.expect("test timeout");
    }
}
```

**Coverage yang diharapkan:**
- Happy path
- Error path (invalid input, wrong key, closed connection)
- Security properties (fail closed, identity verification)

---

## Commit Convention

Gunakan [Conventional Commits](https://www.conventionalcommits.org/):

```
<type>(<scope>): <deskripsi singkat>

[body opsional — jelaskan WHY, bukan WHAT]
```

**Types:**

| Type | Kapan dipakai |
|------|---------------|
| `feat` | Fitur baru |
| `fix` | Bug fix |
| `fix(security)` | Bug fix yang berdampak keamanan |
| `refactor` | Perubahan kode tanpa mengubah behavior |
| `test` | Menambah/memperbaiki test |
| `docs` | Dokumentasi saja |
| `chore` | Dependencies, CI, build scripts |
| `perf` | Optimasi performa |

**Contoh commit yang baik:**
```
fix(security): zeroize passphrase after vault unlock (SEC-04)

String::clear() hanya set len=0 tanpa menimpa memory.
Passphrase bisa recovered dari heap dump. Ganti dengan
zeroize::Zeroize::zeroize() yang secara eksplisit menimpa bytes.
```

**Contoh commit yang kurang baik:**
```
fix stuff         ❌ — tidak deskriptif
update code       ❌ — tidak informatif
WIP               ❌ — jangan push WIP ke main
```

---

## Proses Pull Request

### Checklist Sebelum Submit

```bash
# 1. Tests hijau
cargo test

# 2. Zero warnings
cargo clippy -- -D warnings

# 3. Terformat
cargo fmt --check

# 4. Build release (pastikan tidak ada compile error)
cargo build --release
```

### Template PR

```markdown
## Deskripsi
Jelaskan apa yang berubah dan mengapa.

## Jenis Perubahan
- [ ] Bug fix
- [ ] Fitur baru
- [ ] Perubahan yang breaking backward compatibility
- [ ] Perubahan keamanan

## Checklist
- [ ] `cargo test` — semua pass
- [ ] `cargo clippy -- -D warnings` — zero warnings
- [ ] `cargo fmt --check` — terformat
- [ ] Dokumentasi diperbarui (jika perlu)
- [ ] CHANGELOG diperbarui (jika perlu)

## Security Consideration
[Jika relevan: apakah perubahan ini menyentuh crypto, key material,
networking, atau threat model? Jelaskan implikasinya.]
```

### Review Process

1. Maintainer review dalam beberapa hari (tidak ada SLA formal)
2. Feedback diberikan via komentar PR
3. Request changes harus di-address sebelum merge
4. Squash merge ke `main` — history commit PR tidak dipertahankan

---

## Security Policy

**Jangan buka public issue untuk kerentanan keamanan.**

Kebijakan pelaporan kerentanan (kanal, scope in/out, response time, versi yang
didukung) sudah dipindah seluruhnya ke [SECURITY.md](SECURITY.md) — dokumen itu
satu-satunya sumber acuan, supaya tidak ada dua kebijakan berbeda yang bisa basi
seperti sebelumnya (kanal kontak, scope, dan SLA di sini sudah usang sejak milestone
awal proyek). Kanal utama saat ini: [GitHub Private Security
Advisory](https://github.com/0xAre/alter/security/advisories/new), bukan email pribadi
maintainer.

---

## Arsitektur & Desain

### Prinsip yang Tidak Boleh Dilanggar

1. **No Server** — Tidak boleh ada komunikasi ke server pihak ketiga selain Tor network
2. **Fail Closed** — Jika ada keraguan dalam autentikasi/verifikasi → putus koneksi, jangan lanjutkan
3. **Ephemeral by Design** — Kunci sesi tidak boleh di-persist; `ZeroizeOnDrop` wajib
4. **Oracle Safety** — Error untuk operasi kriptografi harus ambigu (tidak membocorkan info)

### Menambah Fitur yang Menyentuh Crypto

Sebelum membuat perubahan pada `crypto/`, `identity/`, atau `session/`:

1. Baca `PRD-alter-v0.3.md` — terutama bagian Security Tiers
2. Buka Issue dulu untuk diskusi arsitektur
3. Tandai PR dengan label `security-review`
4. Sertakan analisis dampak terhadap threat model

### Menambah Dependencies

Setiap dependency baru wajib dipertimbangkan:

| Pertanyaan | Harapan |
|-----------|---------|
| Apakah di-maintain aktif? | Ya |
| Apakah punya audit independen? | Lebih baik ya |
| Apakah bisa dikurangi dengan stdlib? | Coba dulu |
| Apakah menambah build time signifikan? | Minimal |
| Apakah butuh native library (OpenSSL, dll)? | Hindari — pakai pure-Rust |

---

## Pertanyaan?

Buka [Discussion](https://github.com/0xAre/alter/discussions) atau Issue dengan label `question`.
