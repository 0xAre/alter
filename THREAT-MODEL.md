# Threat Model ALTER

> Dokumen konsolidasi: apa yang ALTER lindungi, apa yang **tidak**, dan mengapa. Ini bukan
> dokumen baru secara substansi — fakta di sini sudah tersebar di beberapa sumber:
> [LAPORAN-AUDIT-KEAMANAN.md](LAPORAN-AUDIT-KEAMANAN.md) dan komentar kode (mayoritas isi
> dokumen ini — kripto, vault, panic-wipe, presence, obfs4), [PRD-alter-v0.5.md](PRD-alter-v0.5.md)
> bagian 7 "Keamanan" (khusus untuk bagian file-transfer dari peer — PRD itu scope-nya
> hanya fitur FT-01, bukan keamanan proyek menyeluruh), dan [PLAN-RELEASE-v1.0.0.md](PLAN-RELEASE-v1.0.0.md)
> (untuk keputusan defer-ke-v2: R-05/Gosling, obfs4 pluggable-transport). Tujuan dokumen ini
> hanya mengumpulkannya jadi satu rujukan yang jujur dan mudah dicek ulang terhadap kode nyata.
>
> Prinsip yang dipegang di sini sama seperti prinsip audit internal proyek: **jangan overclaim**.
> Kalau sesuatu tidak terbukti benar di kode, jangan ditulis seolah-olah aman.

---

## 1. Model Ancaman (Adversary)

ALTER adalah chat P2P terenkripsi end-to-end yang berjalan di terminal, tanpa server, dengan
Tor sebagai jalur transport default dan LAN sebagai opsi lokal. Berikut siapa lawan yang
diasumsikan, dan batas pasti dari apa yang **bisa** dan **tidak bisa** mereka lakukan.

### 1.1 Passive network observer (ISP, operator jaringan lokal)

- **Tidak bisa** membaca isi pesan atau file — semua data sesi dilindungi Noise_IK
  (mutual authentication + forward secrecy) dengan AEAD ChaCha20Poly1305 per frame.
- **Tidak bisa**, dengan mudah, menentukan siapa berbicara dengan siapa — koneksi berjalan
  lewat Tor onion service, bukan alamat IP langsung.

### 1.2 Peer jahat / kontak yang terkompromi

- **Tidak bisa** menyamar (impersonate) sebagai kontak lain. Verifikasi identitas bersifat
  *fail-closed*: responder memverifikasi `remote_static` peer terhadap kunci kontak yang
  tersimpan, dan setiap ketidaksesuaian langsung menolak sesi lewat `Error::IdentityMismatch`
  (`src/error.rs:42`, dipakai di `src/session/mod.rs:148`). Tidak ada jalur auth-bypass di
  kode produksi — `run_session` selalu dipanggil dengan kunci peer yang diketahui.
- **Tidak bisa** membaca pesan tanpa memiliki kunci privat kontak yang sah — enkripsi Noise_IK
  bergantung pada key pair kontak, bukan sesuatu yang bisa dipalsukan dari sisi peer.

### 1.3 Adversary dengan akses fisik ke mesin, SAAT aplikasi tidak berjalan

- Data-at-rest dilindungi vault terenkripsi Argon2id, format **v3 multi-slot** tanpa oracle
  (`src/identity/vault.rs`, konstanta `VAULT_V3_SIZE`, `V3_N_SLOTS = 32`).
- Sifat "tanpa oracle": setiap passphrase yang dicoba — benar atau salah — membuka sesuatu
  yang tampak plausible (Password Manager fungsional & persisten di slot rute). Tidak ada
  sinyal yang membedakan "passphrase benar" dari "passphrase salah, tapi dibuka decoy". Ini
  memberi **plausible deniability** terhadap tekanan/koersi ("tunjukkan semua password kamu").

### 1.4 Adversary forensik SETELAH aplikasi dipaksa berhenti

- Hotkey panic-wipe `Ctrl+Shift+X` men-trigger zeroize menyeluruh atas secret di memori
  (`src/tui/mod.rs:392` set `should_panic_wipe`, dieksekusi di `src/tui/mod.rs:281`). Deteksi
  key event sengaja menerima baik `Char('x')` maupun `Char('X')` + modifier CONTROL, karena
  banyak terminal melaporkan Ctrl+Shift+X sebagai huruf kecil + modifier, bukan huruf besar
  (`src/tui/mod.rs:416-420`).
- `mlock` + `madvise(MADV_DONTDUMP)` (Linux) mencegah halaman memori berisi secret masuk ke
  swap atau core dump (`src/platform.rs:7,26,61-62`). Implementasi ini **status-aware**: bila
  `mlock`/`VirtualLock` gagal, `app.mlock_failed` diset (`src/tui/app.rs:132,335`) dan badge
  peringatan ditampilkan di header UI (`src/tui/ui/main.rs:183-184`) — bukan silent fail.

---

## 2. Yang Dilindungi

Semua poin di bawah sudah diverifikasi lewat audit internal
([LAPORAN-AUDIT-KEAMANAN.md](LAPORAN-AUDIT-KEAMANAN.md)) dan/atau ditelusuri ulang ke kode saat
dokumen ini ditulis.

| Aspek | Perlindungan |
|---|---|
| **Isi pesan & file** | End-to-end via Noise_IK; ChaCha20Poly1305 AEAD per frame; padding blok 256-byte yang menyamarkan panjang pesan kasar dari network observer. |
| **Integritas file transfer** | SHA-256 end-to-end **plus** AEAD per-chunk dari Noise — dua lapis independen. Mismatch SHA-256 memicu auto-cancel, tidak ada file tersisa di disk, buffer di-zeroize. |
| **Identitas kontak** | Ed25519 + verifikasi fail-closed (`Error::IdentityMismatch`). Tidak ada downgrade dari invite code v2 ke v1 — invite 64-byte (format v1 lama, tanpa `client_auth_pub`) ditolak eksplisit (`src/contacts/mod.rs:137-142`), bukan diterima dengan fallback diam-diam. |
| **Presence terhadap non-kontak** | Tor v3 Restricted Discovery — onion service hanya reachable oleh kontak yang punya `client_auth` key terdaftar di `authorized_keys`. LAN discovery (mDNS) **default OFF**, opt-in eksplisit lewat flag `--lan` (`src/main.rs:33,88,168`). |
| **Secret di memori** | Zeroize-on-drop menyeluruh: passphrase, kunci PM, plaintext sesi, buffer chat/input saat panic-wipe. Disiplin `ZeroizeOnDrop` konsisten pada `KeyBundle`/`IdentityKey`/`NoiseKey`/`SelfKeys`. |
| **Vault** | Tidak ada oracle deniability (lihat 1.3) — setiap passphrase membuka Password Manager yang fungsional & persisten; seluruh vault di-re-randomize setiap kali ditulis, bukan hanya slot yang berubah. |
| **File yang diterima dari peer** | Path traversal di nama file di-strip — hanya basename via `Path::file_name()` (`src/tui/chat.rs:650,777`), tidak pernah auto-execute, dan disimpan ke `~/Documents/vault-exports/` — folder yang secara sengaja menyamar sebagai lokasi export Password Manager untuk plausible deniability tambahan. |
| **Nama proses** | Flag `--process-name` mengubah comm-name/thread-name (Linux/macOS) dan judul konsol OS (Windows) — lihat batasan penuhnya di bagian 3. |

---

## 3. Yang TIDAK Dilindungi / Non-Goals Eksplisit

Bagian ini sengaja ditulis blak-blakan. Kalau sesuatu bukan proteksi penuh, ia **tidak** ditulis
seolah aman di sini.

- **Traffic correlation oleh adversary yang mengontrol banyak relay Tor.** Ini batasan inheren
  arsitektur Tor itu sendiri, di luar kendali ALTER sebagai aplikasi di atasnya.
- **Metadata ukuran file & durasi transfer terlihat oleh peer** (by design — dibutuhkan untuk
  menampilkan progress bar). Metadata ini **tidak** terlihat oleh network observer di luar,
  karena tetap berada di dalam enkripsi Noise — hanya peer lawan bicara yang melihatnya.
- **Keamanan file setelah disimpan ke disk lokal** di luar scope ALTER. Begitu file diterima
  dan disimpan, perlindungannya menjadi tanggung jawab full-disk-encryption dan kebersihan OS
  pengguna, bukan ALTER.
- **`--process-name` bukan penyembunyian penuh dari command line.** Flag ini hanya mengubah
  comm-name/thread-name (Linux/macOS via `prctl(PR_SET_NAME)`) dan judul konsol (Windows) —
  `/proc/<pid>/cmdline` di Linux dan Task Manager di Windows **tetap** menampilkan command line
  atau nama image asli, termasuk flag `--process-name` itu sendiri. Ini limitation yang
  terdokumentasikan secara eksplisit (lihat PROC-1 di laporan audit), bukan proteksi penuh dari
  `ps aux` atau alat serupa.
- **`ALTER_PASSPHRASE` env var (jika dipakai) sempat terekspos** ke `/proc/<pid>/environ` sebelum
  di-`remove_var`. Ada mitigasi — env var dihapus segera setelah dibaca — tapi tetap ada window
  waktu kecil sebelum penghapusan itu terjadi. Rekomendasi: hindari env var untuk passphrase di
  lingkungan multi-user atau shared.
- **Online presence leak belum tertutup.** Arsitektur full Gosling — yang menyembunyikan *kapan*
  user online/reachable, bukan cuma *dari siapa* — **belum diimplementasikan**. Ini
  known-gap saat ini, di-deferred ke v2. Jangan diklaim sudah aman sampai benar-benar
  diimplementasikan. Rincian yang perlu jujur diketahui (per v0.7):
  - **Kontak yang sudah authorized dapat mendeteksi kita online.** Accept loop onion service
    (`handle_rend_requests`, `src/transport/tor.rs`) berjalan terus dan auto-accept rendezvous
    dari kontak yang punya client-auth key — connect Tor-level yang sukses = aplikasi sedang
    berjalan. Ini **inheren di arsitektur sejak M5**, bukan regresi baru; restricted discovery
    membatasinya HANYA ke kontak yang tertaut invite, bukan menghilangkannya.
  - **Indikator presence di TUI (v0.7) murni pasif** — derivat sesi yang benar-benar terjadi
    (handshake sukses), RAM-only, per-run, dibersihkan saat panic-wipe, tanpa kanal jaringan
    baru dan tanpa polling. Ia tidak menambah kebocoran apa pun di jaringan; lihat
    [PRD-alter-v0.7.md](PRD-alter-v0.7.md) Bagian 6 untuk evaluasi trade-off lengkap, termasuk
    alasan penolakan permanen presence broadcast/polling otomatis dan status "sedang di room
    lain" (membocorkan pola komunikasi).
  - **(M10, v0.7.1) Kategori presence kedua: "perangkat terjangkau".** Selain presence dari sesi
    penuh, ALTER kini juga mencatat saat dial Tor kita SUKSES tapi peer belum membalas handshake
    (`PresenceKind::DeviceReachable`, ditampilkan `· on N mnt`). Ini **bukan** kanal baru — dial
    itu sendiri sudah terjadi (user menekan Enter); yang berubah hanyalah ALTER kini membaca dan
    menampilkan hasilnya, bukan membuangnya sebagai error generik. Riset eksplisit dilakukan
    sebelum fitur ini dibangun: arti-client 0.43 **tidak** mengekspos API "cek descriptor tanpa
    rendezvous" (grep API publik, 18 Jul 2026) — sehingga probe manual on-demand yang semula
    direncanakan (M10 draft awal) **dibatalkan permanen**, karena satu-satunya cara menjangkau
    onion service adalah rendezvous penuh, yang akan meninggalkan jejak connect nyata di peer
    setiap kali di-probe. Presence derivat menghindari trade-off itu sepenuhnya dengan tidak
    pernah menginisiasi koneksi baru khusus untuk mengecek kontak.
- **Library protokol Noise (`snow` crate) belum menjalani audit eksternal formal.** Ini adalah
  acknowledged risk yang di luar kendali langsung proyek ALTER — kripto inti ALTER bertumpu
  pada kebenaran implementasi `snow`.
- **obfs4/pluggable-transport tidak aktif.** Kode saat ini hanya mendeteksi keberadaan biner
  `lyrebird`/`obfs4proxy` di PATH untuk menampilkan badge status di UI. **Tidak ada** integrasi
  PT aktif, dan biner tersebut **tidak pernah** di-spawn di rilis saat ini — diverifikasi ulang
  5 Juli 2026 via `grep -rn "Command::new" src/`, yang menghasilkan nol match di seluruh
  codebase. Fitur ini deferred ke v2. Saat integrasi PT nyata benar-benar terjadi nanti, risiko
  PATH-hijack/TOCTOU pada resolusi biner **wajib** ditinjau ulang — celah ini laten (belum
  eksploitable) hanya karena kode belum pernah memanggil biner itu.
- **Model "Room-Bound Sync" tidak punya riwayat pesan lintas sesi maupun offline messaging.**
  Ini **desain yang disengaja** (ephemeral by design), bukan keterbatasan tak sengaja. Namun
  implikasi praktisnya harus jelas: kalau kedua pihak tidak online bersamaan, **tidak ada cara**
  mengirim pesan sama sekali — tidak ada antrean, tidak ada store-and-forward.
- **RUSTSEC-2023-0071 (Marvin Attack, RSA timing side-channel) diabaikan secara sadar di CI**
  (lihat `ignore = ["RUSTSEC-2023-0071"]` di `.cargo/audit.toml:9`). Advisory ini masuk lewat
  dependensi transitif `arti-client -> ssh-key-fork-arti -> rsa`, dipakai untuk autentikasi
  relay Tor internal — **bukan** bagian dari jalur kripto E2E ALTER (Noise_IK/ChaCha20Poly1305).
  Alasan lengkap penilaian ada di `.cargo/audit.toml`.

---

## 4. Keputusan Arsitektur Locked (relevan keamanan)

Beberapa hal yang tampak seperti "bisa diperbaiki" sengaja **tidak** diubah, karena mengubahnya
akan memutus kompatibilitas dengan kontak/peer yang sudah ada.

- **`derive_tor_client_auth_secret_seed` (`src/contacts/mod.rs:81`) sengaja tetap raw-hash
  BLAKE2s**, bukan HKDF seperti KDF kontak lainnya (`derive_contacts_key` sudah migrasi ke
  HKDF-SHA256). Pubkey yang diturunkan dari fungsi ini dibagikan ke peer untuk restricted
  discovery Tor — peer menyimpannya di `authorized_keys` milik mereka sendiri, di luar kendali
  ALTER. Mengganti KDF di sini akan memutus otorisasi **semua kontak lama** tanpa jalur migrasi
  yang mungkin, karena tidak ada cara memberi tahu semua peer lama untuk memperbarui
  `authorized_keys` mereka secara serempak. Locked — breaking-change lintas-peer bila diubah
  tanpa migrasi eksplisit yang disetujui ulang.

---

## 5. Cara Membaca Dokumen Ini

Setiap klaim spesifik di atas (nama file, fungsi, error variant, hasil grep) sudah ditelusuri
ulang terhadap kode nyata di repo ini per tanggal dokumen ditulis — bukan disalin buta dari
laporan lama. Kalau ada perubahan kode yang membuat salah satu klaim di atas basi, dokumen ini
harus diperbarui bersamaan, bukan dibiarkan menyimpang dari implementasi.

Untuk detail temuan audit lengkap (termasuk yang sudah ditutup dan histori commit perbaikannya),
lihat [LAPORAN-AUDIT-KEAMANAN.md](LAPORAN-AUDIT-KEAMANAN.md). Untuk spesifikasi fitur dan
keputusan desain per fitur, lihat PRD terbaru [PRD-alter-v0.7.md](PRD-alter-v0.7.md) — khususnya
Bagian 6 untuk evaluasi trade-off presence; [PRD-alter-v0.5.md](PRD-alter-v0.5.md) tetap acuan
untuk spesifikasi file transfer (FT-01).
