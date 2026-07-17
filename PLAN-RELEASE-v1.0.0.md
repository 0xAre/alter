# Rencana Rilis ALTER v1.0.0

> **Status dokumen:** Draft v1 — 5 Juli 2026
> **Titik awal:** v0.5.7 (M0–M6 + FT-01 selesai, audit keamanan tuntas semua severity, 89 test)
> **Base dokumen:** [PRD-alter-v0.5.md](PRD-alter-v0.5.md), [LAPORAN-AUDIT-KEAMANAN.md](LAPORAN-AUDIT-KEAMANAN.md)
>
> **Adendum 17 Juli 2026 — tangga versi §5 sudah menyimpang dari kenyataan; exit criteria §2 tetap
> mengikat.** Rilis aktual setelah dokumen ini ditulis: v0.5.8 (SECURITY.md + THREAT-MODEL.md +
> install.sh + SHA256SUMS → **RR-6 & RR-7 sebagian besar terpenuhi lebih awal**), v0.6.0 (WS-0
> selesai: reply UX-02 final + fitur UX lain), v0.6.1 (perf koneksi/transfer), v0.7.0 (scope
> BARU di luar rencana ini — transparansi koneksi, `--version` [RR-catatan: `alter --version`
> yang diminta template bug report kini benar-benar ada], presence pasif; lihat
> [PRD-alter-v0.7.md](PRD-alter-v0.7.md)). Yang MASIH terbuka menuju 1.0: RR-1 (verifikasi
> Linux/macOS), RR-2 (konfirmasi CI hijau end-to-end), RR-3 (fuzz benar-benar dijalankan),
> RR-4 (interop dua-peer terdokumentasi — sebagian akan tertutup oleh uji manual M8 di
> [ROADMAP-v0.7.md](ROADMAP-v0.7.md)), RR-5 (review residual final), dan seluruh WS-6/WS-7.
> Nomor versi berikutnya menuju 1.0 dibebaskan dari tabel §5 — pegang kriterianya, bukan angkanya.

---

## 1. Ringkasan Eksekutif

ALTER sudah **fitur-lengkap** untuk scope inti yang dijanjikan: chat teks P2P E2E, Tor
onion service built-in, LAN fallback, vault dual-slot dengan password-manager decoy, dan
transfer file ephemeral hingga 4 GB. Audit keamanan menyeluruh sudah menutup temuan dari
Critical sampai Info.

Yang memisahkan v0.5.7 dari **v1.0.0** bukan fitur baru, melainkan **kepercayaan produksi**:
verifikasi lintas-platform, pengujian interop dunia-nyata, penutupan residual yang selama ini
"sengaja ditunda", dokumentasi keamanan yang layak dipublikasi, dan rilis yang terverifikasi
(checksum + signature). v1.0.0 adalah pernyataan: *"protokol dan format sudah stabil, aman
dipakai, dan tidak akan breaking tanpa mayor bump."*

> **Prinsip rilis 1.0:** Feature-freeze pada scope inti. Semua energi ke **stabilitas,
> verifikasi, dan kepercayaan** — bukan menambah permukaan serang baru.

---

## 2. Definisi "Release-Ready" (Exit Criteria 1.0.0)

v1.0.0 boleh di-tag hanya jika **semua** berikut terpenuhi:

| # | Kriteria | Status awal |
|---|---|---|
| RR-1 | Build hijau + `clippy -D warnings` + seluruh test pass di **Windows, Linux, macOS** | ⚠ hanya diverifikasi di Windows |
| RR-2 | CI GitHub Actions (clippy+test+audit) **hijau end-to-end**, dikonfirmasi via run nyata | ⚠ belum dikonfirmasi hijau |
| RR-3 | Fuzz target benar-benar **dijalankan** (bukan hanya compile), ≥ 30 menit/target tanpa crash | ❌ belum pernah dijalankan |
| RR-4 | Interop dua-peer nyata terverifikasi: LAN, Tor lintas-jaringan, file transfer > 100 MB | ❌ belum ada bukti terdokumentasi |
| RR-5 | Semua residual keamanan ditutup **atau** didokumentasikan eksplisit sebagai known-limitation | 🟡 sebagian |
| RR-6 | `SECURITY.md`, `THREAT-MODEL.md`, atribusi lisensi pihak-ketiga tersedia | ❌ belum ada |
| RR-7 | Artefak rilis punya **checksum (SHA-256)** dan mekanisme verifikasi terpublikasi | ❌ belum ada |
| RR-8 | Skrip instalasi tervalidasi di ketiga OS (saat ini hanya `install.ps1`/Windows) | ⚠ Windows-only |
| RR-9 | `CHANGELOG` + README + versi Cargo konsisten menunjuk `1.0.0` | ❌ belum |
| RR-10 | Tidak ada pekerjaan uncommitted yang setengah jadi di `main` | ⚠ ada WIP reply UX-02 |

---

## 3. Scope Guard — Apa yang MASUK vs. DEFER ke v2

**MASUK ke 1.0.0 (stabilisasi + polish kecil):**
- Penyelesaian fitur *in-flight* UX-02 (pilih pesan untuk dibalas / Ctrl+R) — sudah setengah jalan.
- Perbaikan UX kecil yang tidak menyentuh protokol/kripto/format wire.
- Semua item verifikasi & dokumentasi di §2.

**DEFER ke v2 (locked, jangan tarik ke 1.0 tanpa keputusan eksplisit):**
- **R-05** — full presence-privacy (arsitektur Gosling penuh, anti online-leak).
- **obfs4/PT v2** — integrasi pluggable transport penuh + UI konfigurasi bridge (dan review ulang
  L-05 TOCTOU baru relevan di sini).
- **FT-02** — streaming media, transfer multi-file, resume setelah disconnect, transfer offline.
- **Audit eksternal `snow`/Noise (R-06)** — di luar kendali proyek; dicatat sebagai known-risk, bukan blocker rilis.

> **Rasional feature-freeze:** setiap fitur v2 di atas menambah permukaan serang atau menyentuh
> jalur kripto/transport yang delicate. Menariknya ke 1.0 menunda rilis dan melemahkan jaminan
> stabilitas yang justru menjadi *inti makna* rilis 1.0.

---

## 4. Workstream & Fase

Dipecah jadi 7 workstream. Sebagian bisa paralel; urutan versi di §5.

### WS-0 — Bersihkan pekerjaan in-flight
- Selesaikan **UX-02 (Ctrl+R pilih pesan balas)**: handler navigasi sudah ada di `chat.rs`,
  tapi belum ada rendering highlight pesan terpilih di `ui/main.rs`, dan belum ada test.
  - [ ] Render sorotan visual pesan terpilih (border/warna) di area chat.
  - [ ] Test: navigasi ↑/↓ melewati System line; Enter mengisi `replying_to`; Esc batal bersih.
  - [ ] Verifikasi interaksi dengan scroll viewport (delta `visual_lines` sudah dihitung — uji batas).
- Commit + bump ke **v0.6.0** (fitur UX terakhir sebelum freeze).

### WS-1 — Kualitas kode & pengujian
- [ ] **Jalankan fuzz sungguhan** (RR-3): dari WSL/Linux, `cargo install cargo-fuzz`, nightly,
      `cargo fuzz run` untuk ke-4 target (`decode_invite`, `deserialize_contacts`,
      `padding_unpad`, `pmstore_from_plaintext`). Simpan corpus + laporan di `fuzz/`.
- [ ] Tambah target fuzz untuk **parser wire FT-01** (FileHeader JSON + chunk framing) — permukaan
      input dari peer yang belum di-fuzz.
- [ ] Ukur coverage test (`cargo llvm-cov`) pada modul kritis (crypto, session, vault, transport
      framing). Target: tidak ada jalur decrypt/parse peer-input yang tak ter-test.
- [ ] Property test untuk `padding pad/unpad` round-trip dan `frame` encode/decode.

### WS-2 — Verifikasi lintas-platform (RR-1)
- [ ] Build + test penuh di **Linux (x86_64-gnu)** dan **macOS (aarch64)** — bukan hanya
      lewat CI, tapi jalankan TUI-nya sekali secara manual di tiap OS (bootstrap Tor,
      unlock vault, buat identitas).
- [ ] Verifikasi `platform.rs`: `prctl` (Linux), `pthread_setname_np` (macOS), `mlock`/`madvise`
      benar-benar aktif dan tidak silent-fail per-OS.
- [ ] Konfirmasi build Windows tetap tidak butuh OpenSSL/perl (rustls+ring), dan NASM path CI benar.

### WS-3 — Interop & field testing (RR-4)
- [ ] **LAN**: dua host di jaringan sama, `--lan`, mDNS discovery + handshake + chat + file kecil.
- [ ] **Tor lintas-jaringan**: dua peer di jaringan berbeda (mis. rumah ↔ tethering seluler),
      invite v2, restricted discovery, sampai `ONLINE` + chat. Catat waktu bootstrap nyata.
- [ ] **File besar via Tor**: transfer > 100 MB (uji dynamic timeout, progress, SHA-256 verify,
      modal ConfirmLarge). Konfirmasi tidak ada partial file saat room ditutup di tengah.
- [ ] **Matriks versi**: peer v0.5.x lama ↔ v1.0.0 (uji fallback text-only Capability, dan pesan
      "peer tidak mendukung file transfer").
- [ ] Dokumentasikan hasil sebagai runbook di `docs/INTEROP-TEST.md` (checklist yang bisa diulang).

### WS-4 — Keamanan: tutup residual & finalisasi (RR-5)
- [ ] **L-05 (obfs4 TOCTOU)** — konfirmasi ulang tetap laten (tak ada `Command::new` dari
      `detect()`); dokumentasikan sebagai "aktif hanya bila PT v2 dieksekusi (v2)".
- [ ] **CI cargo-audit hijau** (RR-2) — push, trigger run, konfirmasi hijau. Review 4 warning
      transitif arti (bincode/paste/lru/memmap2): tetap `ignore` terdokumentasi atau upgrade bila upstream sudah rilis.
- [ ] Review final `derive_tor_client_auth_secret_seed` (raw-hash BLAKE2s, locked) — pastikan
      komentar "jangan ubah, breaking lintas-peer" masih akurat dan terdokumentasi di THREAT-MODEL.
- [ ] Pass `cargo audit` + `cargo deny` (lisensi + advisory) bersih sebelum tag.

### WS-5 — Dokumentasi & compliance (RR-6, RR-8)
- [ ] **`SECURITY.md`** — kebijakan pelaporan kerentanan (kontak, PGP opsional, SLA respons).
- [ ] **`THREAT-MODEL.md`** — apa yang dilindungi ALTER dan apa yang **tidak** (traffic
      correlation Tor, keamanan file setelah disimpan, metadata ukuran file, `--process-name`
      hanya comm/thread bukan argv). Sudah tersebar di PRD/audit — konsolidasikan jadi satu dokumen jujur.
- [ ] Atribusi lisensi pihak-ketiga (`cargo about` → `THIRD-PARTY-LICENSES.html`) — kepatuhan GPL-3.0.
- [ ] Skrip instalasi **Linux/macOS** (`install.sh`) setara `install.ps1`, tervalidasi.
- [ ] Review README: tabel status M0–M6 sudah benar, tambahkan bagian "verifikasi checksum".
- [ ] Man page / `--help` lengkap dan akurat (khususnya batasan `--process-name`, risiko `ALTER_PASSPHRASE`).

### WS-6 — Release engineering (RR-7)
- [ ] Tambah **checksum SHA-256** ke `release.yml` — hasilkan `SHA256SUMS` dan lampirkan ke GH Release.
- [ ] Pertimbangkan **signing**: minisign/cosign untuk artefak, publikasikan public key di README.
- [ ] Verifikasi `--locked` build reproducible sejauh mungkin (dokumentasikan toolchain + target).
- [ ] Uji jalur download end-to-end: `install.ps1 -Version v1.0.0` menarik artefak yang benar.
- [ ] (Opsional) build musl statis Linux untuk portabilitas maksimum.

### WS-7 — Peluncuran
- [ ] Feature-freeze diumumkan; buka branch `release/1.0`.
- [ ] Tag **`v1.0.0-rc.1`** → jalankan seluruh matriks §2 sekali penuh.
- [ ] Perbaikan hanya bugfix selama window RC (mis. 1 minggu).
- [ ] Bump `Cargo.toml` → `1.0.0`, finalisasi CHANGELOG, tag **`v1.0.0`**.
- [ ] Verifikasi GH Release: 3 binary + `SHA256SUMS` (+ signature) terlampir dan bisa diunduh.

---

## 5. Urutan Versi & Milestone

| Versi | Isi | Gerbang keluar |
|---|---|---|
| **v0.6.0** | WS-0 selesai (UX-02 reply final + test). Feature-freeze mulai. | 89→~95 test pass, clippy bersih |
| **v0.7.0** | WS-1 + WS-2 (fuzz dijalankan, coverage, lintas-platform hijau) | RR-1, RR-2, RR-3 |
| **v0.8.0** | WS-3 (interop & field test terdokumentasi) | RR-4 |
| **v0.9.0** | WS-4 + WS-5 (residual ditutup, dokumen keamanan & compliance) | RR-5, RR-6, RR-8 |
| **v1.0.0-rc.1** | WS-6 (release engineering) + freeze code | RR-7, RR-9, RR-10 |
| **v1.0.0** | RC bersih tanpa bug blocker | **Semua RR-1..RR-10** |

> Penomoran boleh dipadatkan (mis. gabung v0.8/v0.9) bila workstream selesai lebih cepat — yang
> mengikat adalah **exit criteria §2**, bukan jumlah rilis antara.

---

## 6. Risk Register

| Risiko | Dampak | Mitigasi |
|---|---|---|
| Tor bootstrap lambat/diblokir di jaringan uji | Interop test (WS-3) tak konklusif | Uji di ≥2 jaringan berbeda; catat elapsed; v0.5.7 sudah tampilkan hint diagnostik |
| Perbedaan perilaku macOS (`pthread`, `mlock`) | Silent security-degradation | Jalankan TUI manual di macOS nyata, bukan hanya CI headless |
| `cargo fuzz` di Windows-MSVC bermasalah historis | Fuzz tak jalan | Jalankan dari **WSL 2** (Ubuntu). Prasyarat: aktifkan fitur "Virtual Machine Platform" (BIOS virtualisasi sudah ON) + reboot; WSL 1 TIDAK memadai (mlock/madvise/libFuzzer tak reliabel — beri rasa aman palsu). Lihat catatan WS-1/WS-2. |
| Warning transitif arti (bincode/paste/lru/memmap2) jadi advisory aktif | CI audit merah | Pantau upstream; `ignore` terdokumentasi hanya untuk yang benar-benar unmaintained/unsound non-eksploitable |
| Ekspektasi user "1.0 = fitur v2" | Scope creep, rilis molor | §3 scope guard eksplisit; keputusan §7 dikonfirmasi di awal |
| KDF/format wire ternyata perlu diubah setelah 1.0 | Breaking lintas-peer | Kunci & fuzz semua parser SEKARANG (WS-1) sebelum "stabil" dijanjikan |

---

## 7. Keputusan yang Perlu Konfirmasi Anda

1. **Scope 1.0 = stabilisasi murni?** Rencana ini mengasumsikan feature-freeze dan defer R-05 /
   obfs4-UI / FT-02 ke v2 (konsisten dengan keputusan locked). Konfirmasi, atau sebutkan fitur v2
   mana yang wajib masuk 1.0.
2. **Signing artefak** — pakai minisign/cosign, atau cukup checksum SHA-256 saja untuk 1.0?
3. **Target platform 1.0** — cukup Windows/Linux-gnu/macOS-arm64 (matriks CI sekarang), atau
   tambah Linux-musl statis & macOS-x86_64?
4. **Man page** — perlu halaman `man` Unix formal, atau cukup `--help` yang lengkap?

---

## 8. Definition of Done (checklist tag v1.0.0)

- [ ] RR-1..RR-10 (§2) semua ✅
- [ ] `cargo test` (semua OS), `clippy -D warnings`, `cargo audit`, `cargo deny` bersih
- [ ] Fuzz dijalankan, laporan disimpan, tak ada crash tersisa
- [ ] Interop runbook (`docs/INTEROP-TEST.md`) diisi dengan hasil nyata
- [ ] `SECURITY.md` + `THREAT-MODEL.md` + atribusi lisensi ada
- [ ] `install.ps1` + `install.sh` tervalidasi di OS masing-masing
- [ ] GH Release v1.0.0: 3+ binary + `SHA256SUMS` (+ signature) terlampir
- [ ] README, CHANGELOG, `Cargo.toml` konsisten `1.0.0`
- [ ] `git status` bersih; tidak ada WIP di `main`
