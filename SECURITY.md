# Security Policy

Kebijakan pelaporan kerentanan keamanan untuk ALTER — chat P2P terenkripsi end-to-end
tanpa server. Dokumen ini adalah **satu-satunya sumber acuan** untuk kebijakan
keamanan proyek (kanal pelaporan, scope, response time) — [Security
Policy di CONTRIBUTING.md](CONTRIBUTING.md#security-policy) hanya menunjuk balik ke
sini, supaya tidak ada dua kebijakan yang bisa berbeda dan basi seiring waktu.

---

## Melaporkan Kerentanan

**Jangan buka public issue untuk kerentanan keamanan.** Issue publik terindeks dan bisa
dieksploitasi sebelum ada perbaikan.

### Kanal utama — GitHub Private Security Advisory

Gunakan fitur bawaan GitHub, **bukan** email pribadi maintainer:

1. Buka tab **Security** di repo [0xAre/alter](https://github.com/0xAre/alter)
2. Klik **"Report a vulnerability"**
   (atau langsung ke <https://github.com/0xAre/alter/security/advisories/new>)
3. Isi laporan — hanya kamu dan maintainer yang bisa melihatnya sampai dipublikasikan

<!-- TODO(maintainer): isi kontak alternatif (email/lainnya) jika mau menyediakan opsi selain GitHub Security Advisory -->

Sertakan dalam laporan:

1. Deskripsi kerentanan
2. Langkah reproduksi
3. Versi ALTER yang terpengaruh (output `alter --version`) & commit hash bila dari source
4. Dampak potensial (apa yang bisa dilakukan penyerang)
5. Saran mitigasi (opsional)

---

## Response Time

Proyek open-source personal — tidak ada SLA formal dari tim/perusahaan. Yang bisa
dijanjikan:

- Direspons **secepat mungkin** sesuai ketersediaan maintainer
- Prioritas lebih tinggi untuk kerentanan yang **bisa dieksploitasi remote** oleh peer/
  adversary jaringan tanpa interaksi tambahan dari korban (mis. bypass autentikasi,
  RCE, kebocoran key material lewat jalur wire)
- Tidak ada jadwal update berkala yang dijamin — kalau perlu info tambahan, maintainer
  akan follow-up lewat advisory yang sama

---

## Versi yang Didukung

ALTER belum mencapai v1.0 dan belum punya kebijakan LTS/backport formal. **Hanya rilis
terbaru** yang didukung dengan perbaikan keamanan. Jika kamu menemukan kerentanan pada
versi lama, upgrade ke rilis terbaru dulu untuk konfirmasi apakah masih reproduksible
sebelum melapor.

---

## Scope

### In scope — mohon laporkan

Kerentanan pada kode ALTER sendiri yang bisa dieksploitasi oleh peer atau adversary
jaringan, termasuk:

- **Kriptografi** — kelemahan pada handshake Noise_IK, penggunaan ChaCha20-Poly1305,
  Ed25519/X25519, atau KDF: Argon2id (vault), HKDF-SHA256 (kunci file kontak). Catatan:
  `derive_tor_client_auth_secret_seed` SENGAJA tetap raw-hash BLAKE2s (bukan HKDF) —
  ini keputusan locked (pubkey dibagikan ke peer untuk restricted discovery, ganti KDF
  akan memutus otorisasi kontak lama), bukan bug — kecuali kamu punya exploit path baru
- **Protokol wire** — framing (`transport/frame.rs`), negosiasi capability, logika
  file transfer (chunking, validasi ukuran/index)
- **TUI** — termasuk parsing input yang berasal dari peer (pesan, invite code, nama
  file yang diterima)
- **Vault / KDF** — enkripsi/dekripsi vault (`identity/vault.rs`), oracle passphrase,
  kebocoran key material dari memori
- **Transport** — LAN (mDNS discovery), Tor onion service (bootstrap, restricted
  discovery, client auth)

### Out of scope — sudah dinilai & didokumentasikan secara sadar

Item di bawah **bukan** bug yang belum ditemukan — ini keputusan model ancaman yang
sudah terdokumentasi di [LAPORAN-AUDIT-KEAMANAN.md](LAPORAN-AUDIT-KEAMANAN.md). Kirim
laporan hanya jika kamu punya bukti baru yang belum dipertimbangkan (lihat poin
terakhir).

- **Traffic correlation Tor** oleh adversary yang mengontrol banyak relay — ini batasan
  inheren jaringan Tor, di luar kendali ALTER sebagai aplikasi di atasnya.
- **Keamanan file setelah disimpan ke disk lokal** oleh user (mis. hasil ekspor/terima
  file) — di luar scope aplikasi begitu file sudah lepas dari proses ALTER.
- **`--process-name` tidak menyembunyikan command line.** Flag ini hanya mengubah nama
  proses yang terlihat (`comm`/judul konsol) — **bukan** `argv`/cmdline. `ps aux`,
  `ps -ef`, dan Task Manager tetap menampilkan command line asli, termasuk flag
  `--process-name` itu sendiri. Ini limitation terdokumentasi (lihat README), bukan
  celah yang belum diketahui.
- **Kerentanan pada dependensi upstream yang sudah dinilai dan diterima secara sadar** —
  saat ini: `RUSTSEC-2023-0071` (Marvin Attack, RSA timing side-channel) pada rantai
  dependensi `arti-client → ssh-key-fork-arti → rsa`, dipakai untuk autentikasi relay
  Tor internal (bagian dari library Tor `arti-client`), **bukan** untuk kriptografi
  end-to-end ALTER sendiri (yang memakai Noise_IK + ChaCha20-Poly1305 + Ed25519 +
  X25519). Advisory ini di-ignore secara eksplisit di CI — lihat `.cargo/audit.toml`
  untuk alasan lengkap. **Kecuali** kamu punya exploit path baru yang belum
  dipertimbangkan dalam penilaian itu — dalam kasus itu tetap laporkan.

---

## Audit Keamanan Internal

ALTER sudah menjalani audit keamanan internal menyeluruh (dimulai 2 Juli 2026). Daftar
temuan asli (severity Critical sampai Info) ada di
[LAPORAN-AUDIT-KEAMANAN.md](LAPORAN-AUDIT-KEAMANAN.md). Semua temuan sudah ditutup atau
dinilai-dan-diterima sebagai residual dengan alasan tertulis — ringkasan perbaikan per
rilis ada di bagian changelog [README.md](README.md); riwayat commit hardening lengkap
ada di git log (mis. `ca9ed86`, `00b7b34`, dan seterusnya).

Ini adalah audit **internal** (telaah kode statik, bukan dynamic testing/fuzzing) —
**belum** ada audit pihak ketiga independen. Laporan kerentanan tetap sangat dihargai
meskipun menyentuh area yang sudah pernah ditinjau.

---

## Continuous Integration

Setiap push dan pull request ke `main` menjalankan gerbang kualitas & keamanan otomatis
(`.github/workflows/ci.yml`):

- `cargo clippy --all-targets -- -D warnings`
- `cargo test --release --locked`
- `cargo audit` (via `rustsec/audit-check`), dengan `RUSTSEC-2023-0071` di-ignore sesuai
  penjelasan di atas

---

## Proses Setelah Laporan Diterima

1. Maintainer meninjau laporan lewat GitHub Security Advisory
2. Diskusi/klarifikasi (jika perlu) dilakukan di thread advisory yang sama — tetap
   private sampai fix siap
3. Setelah fix tersedia, advisory bisa dipublikasikan (dengan kredit ke reporter, kecuali
   diminta anonim) dan CVE diajukan bila relevan

---

*Lihat juga: [CONTRIBUTING.md](CONTRIBUTING.md) untuk proses kontribusi umum, dan
[LAPORAN-AUDIT-KEAMANAN.md](LAPORAN-AUDIT-KEAMANAN.md) untuk riwayat audit lengkap.*
