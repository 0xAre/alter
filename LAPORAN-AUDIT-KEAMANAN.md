# Laporan Audit Keamanan — ALTER v0.5.2

> Audit keamanan menyeluruh terhadap ALTER (P2P serverless encrypted terminal chat, Rust).
> Fokus: *secure-by-design* & *anti-forensik*. Tanggal: 2 Juli 2026. Metode: telaah kode statik
> (manual + 3 sub-audit paralel), read-only, tanpa dynamic testing/fuzzing.
> Cakupan: seluruh `src/` (~8.000 baris), `Cargo.toml`, `.github/`, konfigurasi.

---

## 1. Ringkasan Eksekutif

ALTER dibangun di atas **fondasi kriptografi yang kuat dan pilihan library yang matang**:
Noise_IK (mutual auth + forward secrecy), ChaCha20-Poly1305, Argon2id, X25519/Ed25519,
Tor onion service dengan restricted discovery, dan disiplin `ZeroizeOnDrop` pada tipe kunci inti.
Autentikasi peer **fail-closed dengan benar** (responder memverifikasi `remote_static` terhadap
kontak), padding traffic ada, dan vault v2 tak bisa dibedakan dari data acak. Ini di atas
rata-rata untuk proyek sekelasnya.

Namun, **nilai jual utama produk — anti-forensik & plausible deniability — belum terpenuhi
secara arsitektural**. Tiga kelas masalah paling serius:

1. **Deniability dipatahkan oleh artefak on-disk yang tak terbantahkan.** Vault decoy dirancang
   agar tampak acak, tetapi di sekelilingnya ada direktori `~/.alter/`, **kunci privat onion
   service** (`id-tstate/`), cache Tor, file kontak terenkripsi, dan file yang diterima dalam
   *plaintext* di `~/Documents/vault-exports/`. Semua ini membuktikan ALTER dipakai — decoy PM
   jadi sia-sia.
2. **Kebocoran metadata & rasa aman palsu di lapisan jaringan.** mDNS menyiarkan identitas
   permanen ke seluruh LAN; badge "lyrebird/obfs4" ditampilkan padahal pluggable transport
   **tidak pernah benar-benar dipakai**.
3. **Anti-forensik memori tidak efektif + permukaan DoS jarak jauh.** `mlock` diterapkan pada
   alamat yang salah (SEC-04 praktis mati), panic-wipe tidak menyeluruh, dan file transfer bisa
   memicu OOM/panic dari peer.

**Verdикt:** kripto inti layak dilanjutkan; klaim "anti-forensik / secure by design" **belum
boleh dipasarkan** sampai temuan Critical/High di bawah ditutup.

### Papan skor

| Kategori | Status |
|---|---|
| Kriptografi inti (handshake, AEAD, KDF) | 🟢 Kuat |
| Autentikasi peer (anti-impersonasi) | 🟢 Benar (fail-closed) |
| Indistinguishability vault (vs random) | 🟢 Baik |
| Plausible deniability (end-to-end) | 🔴 Patah (artefak on-disk + oracle UI) |
| Anti-forensik memori (mlock/zeroize/wipe) | 🟠 Sebagian tidak efektif |
| Anti-forensik disk (data-at-rest, jejak) | 🔴 Banyak jejak plaintext |
| Metadata jaringan (Tor/LAN/mDNS) | 🟠 Bocor di LAN; PT palsu |
| Ketahanan DoS jarak jauh | 🟠 Beberapa vektor OOM/panic |
| Proses rekayasa (CI, audit dep) | 🟠 Tidak ada CI test/audit |

### Tabel temuan

| ID | Sev | Judul singkat |
|----|-----|---------------|
| **AF-1** | 🔴 Critical* | Artefak on-disk (kunci onion, kontak, cache Tor, ekspor plaintext) mematahkan deniability |
| **DoS-1** | 🔴 High | Buffering chunk file tak terbatas → OOM jarak jauh |
| **DoS-2** | 🔴 High | `Vec::with_capacity(total_bytes)` dikontrol peer → panic jarak jauh |
| **AF-2** | 🔴 High | `update_pm` tak me-randomize ulang slot B/padding → multi-snapshot bocorkan dual-slot |
| **PD-1** | 🔴 High | Badge "READ-ONLY" membedakan `EmptyPm` dari PM asli (oracle deniability) |
| **PD-2** | 🔴 High | Pesan "passphrase tidak dikenal" mengakui mekanisme decoy |
| **LEAK-1** | 🔴 High | Preview gambar menulis plaintext ke file temp disk |
| **LEAK-2** | 🔴 High | Password/backup-code disalin ke clipboard sistem tanpa auto-clear |
| **MEM-1** | 🔴 High | `mlock` diterapkan sebelum `move` → SEC-04 tidak melindungi lokasi final |
| **NET-1** | 🔴 High | mDNS menyiarkan fingerprint identitas permanen + signature aplikasi ke LAN |
| **NET-2** | 🔴 High | obfs4/lyrebird dideteksi tapi tak pernah dipakai → rasa aman palsu |
| **CFG-1** | 🔴 High | `FS_MISTRUST_DISABLE_PERMISSIONS_CHECKS` dimatikan di **semua** platform |
| **DoS-3** | 🟠 Med/High | Tak ada timeout handshake → slowloris/hang |
| **NET-3** | 🟠 Medium | `authorized_keys` kosong → descriptor onion publik secara diam-diam |
| **NET-4** | 🟠 Medium | Accept loop onion tak terbatas → DoS & queue poisoning |
| **NET-5** | 🟠 Medium | Mode Auto dahulukan LAN walau niatnya Tor → deanonimisasi lokal |
| **NET-6** | 🟠 Medium | `bind(0.0.0.0)` + "koneksi pertama menang" → DoS ketersediaan |
| **MEM-2** | 🟠 Medium | Kegagalan mlock/VirtualLock ditelan diam; MADV_DONTDUMP Linux-only |
| **ZERO-1** | 🟠 Medium | Passphrase `String` tumbuh char-per-char → fragmen tak ternol di heap |
| **ZERO-2** | 🟠 Medium | PM key `[u8;32]` disalin lewat channel/`pm_save` tanpa zeroize |
| **ZERO-3** | 🟠 Medium | Plaintext dekripsi (`pt`) per-frame tak di-zeroize |
| **ZERO-4** | 🟠 Medium | Chunk plaintext tak di-zeroize di jalur sukses reassembly |
| **PW-1** | 🟠 Medium | Panic-wipe tak menyeluruh (chat, input, backup codes tersisa) |
| **PW-2** | 🟠 Medium | Salinan secret di task async tak ter-wipe saat panic |
| **PW-3** | 🟠 Medium | Tipe PM bukan `ZeroizeOnDrop`; panic Rust nyata tak menghapusnya |
| **L-01** | 🟡 Low | Truncation `u16` di `padding::pad` bila data > 65535 (laten) |
| **L-02** | 🟡 Low | `ALTER_PASSPHRASE` via env → bocor lewat `/proc/<pid>/environ` |
| **L-03** | 🟡 Low | Pesan error transport meneruskan path internal (state/cache) |
| **L-04** | 🟡 Low | Panic hotkey rapuh antar-terminal (Ctrl+Shift+X) |
| **L-05** | 🟡 Low | Risiko PATH-hijack/TOCTOU biner PT (laten, saat nanti dieksekusi) |
| **L-06** | 🟡 Low | KDF kontak/onion pakai raw-hash BLAKE2s (bukan HKDF); tanpa 0600/atomic write |
| **PROC-1** | ⚪ Info | SEC-09: `--process-name` tak menimpa `argv`/cmdline; Windows hanya judul konsol |

*AF-1 diberi Critical **relatif terhadap model ancaman yang dinyatakan** (anti-forensik). Secara
kerahasiaan-data murni, dampaknya Medium; secara deniability, ia menggagalkan seluruh premis.

---

## 2. Model Ancaman (asumsi)

- **A1 — Penyitaan perangkat / forensik disk (pasca-tangkap).** Musuh mengimaji disk, mencari
  bukti pemakaian aplikasi & isi komunikasi. *Ini adversary utama sebuah alat anti-forensik.*
- **A2 — Koersi ("rubber-hose").** Musuh memaksa user membuka aplikasi; deniability harus menahan
  "tunjukkan semua passwordmu".
- **A3 — Penyadap pasif LAN** (kafe/kantor/router terkompromi).
- **A4 — DPI/ISP** yang mendeteksi & memblok Tor.
- **A5 — Peer jahat / kontak terkompromi** yang mengirim input berbahaya.

---

## 3. Temuan Rinci

### 🔴 AF-1 — Artefak on-disk mematahkan plausible deniability *(Critical utk model ancaman)*
**File:** `src/main.rs:49-55, 145-161`, `src/tui/contact.rs:8-14`, `src/tui/chat.rs:601-634`,
`src/transport/tor.rs:76-105`

Vault (`~/.alter/id.key`, 4096 B, tampak acak) memang deniable. Tetapi di sekitarnya tersimpan
artefak yang **tidak bisa dibantah** dan langsung membuktikan ALTER + hidden service dipakai:

- `~/.alter/` — nama direktori menyebut produk secara harfiah.
- `~/.alter/id-tstate/` — **kunci privat onion service** persisten. Kepemilikan kunci hidden
  service adalah bukti kuat menjalankan layanan .onion; tidak ada penjelasan "password manager".
- `~/.alter/id-tcache/` — cache konsensus Tor (bukti pemakaian Tor).
- `~/.alter/id-contacts` — file kontak terenkripsi; keberadaannya (12-byte nonce + ciphertext)
  adalah artefak khas ALTER.
- `~/Documents/vault-exports/<ts>_<name>` — **file yang diterima ditulis plaintext** ke disk,
  bahkan nama foldernya sugestif.

**Dampak (A1/A2):** Skema decoy PM mengasumsikan satu-satunya artefak adalah vault. Karena ada
banyak artefak lain yang tak deniable, membuka PM decoy dengan passphrase A tidak menolong —
investigator sudah tahu ini alat chat anti-forensik Tor, dan tahu vault "password manager" itu
punya slot tersembunyi.

**Rekomendasi:**
- Nyatakan dengan jujur di dokumentasi bahwa deniability hanya berlaku bila **seluruh data dir
  berada di volume terenkripsi/tersembunyi** (mis. VeraCrypt hidden volume, LUKS).
- Hindari nama direktori/berkas yang men-*brand* (`.alter`, `vault-exports`). Pertimbangkan nama
  generik & konfigurable, atau simpan semua di satu container terenkripsi tunggal.
- Untuk file diterima: default **jangan** tulis ke disk; bila user memilih simpan, beri peringatan
  eksplisit bahwa itu meninggalkan jejak.
- Pertimbangkan mode "ephemeral Tor state" (state di tmpfs; alamat onion berganti tiap sesi) untuk
  user yang memprioritaskan deniability di atas alamat stabil.

---

### 🔴 AF-2 — `update_pm` tak me-randomize ulang slot B & padding → multi-snapshot membocorkan dual-slot
**File:** `src/identity/vault.rs:353-374`

Saat PM diperbarui, hanya `nonce_a` + `ciphertext_a` yang berubah; `salt_a`, `salt_b`, `nonce_b`,
`ciphertext_b` (slot ALTER), dan padding CSPRNG **tetap byte-identik**:

```rust
let mut new_vault = *vault;
new_vault[V2_OFF_NONCE_A..V2_OFF_CT_A].copy_from_slice(&nonce);
new_vault[V2_OFF_CT_A..V2_OFF_NONCE_B].copy_from_slice(&ct);   // hanya region slot A
Ok(new_vault)
```

**Dampak (A1):** Musuh dengan **dua snapshot** vault (backup, sync cloud, imaging berkala,
Volume Shadow Copy Windows) melihat bahwa hanya rentang byte `76..3992` yang berubah sementara
`4004..4084` selalu sama. Sebuah file "acak 4096 byte" yang punya region statis + region berubah
**bukan** acak — ini menyingkap struktur multi-region (dual-slot), mematahkan indistinguishability
dan mengonfirmasi keberadaan slot tersembunyi.

**Rekomendasi:** Pada setiap penulisan vault, **re-enkripsi ulang seluruh vault**: generate salt
& nonce baru untuk *kedua* slot dan **regenerate padding CSPRNG**. Karena plaintext slot B tak
berubah, cukup re-derive/re-encrypt dengan nonce baru (murah). Tulis secara atomik (temp+rename).

---

### 🔴 PD-1 — Badge "READ-ONLY" membedakan `EmptyPm` dari PM asli (oracle deniability)
**File:** `src/tui/ui/pm.rs:40-44`, `src/tui/auth.rs:106-113`

`open_v2` mengembalikan `AlterMode` / `PmMode` / `EmptyPm`. Hanya `EmptyPm` (passphrase tak
dikenal) yang menyetel `pm_is_readonly = true`, lalu UI menampilkan badge berbeda ("READ-ONLY"
vs "● aktif") dan menonaktifkan tambah/hapus.

**Dampak (A2):** PM asli yang kebetulan kosong (passphrase A benar, belum ada entri) tampak
"● aktif" & bisa menambah; passphrase salah tampak "READ-ONLY" & tak bisa menambah. Pemaksa bisa
membedakan "passphrase yang kamu beri **salah**" dari "PM kosong yang sah" → membuktikan ada
passphrase lain (slot ALTER). Ini menghancurkan invariant never-fail.

**Rekomendasi:** Hilangkan perbedaan teramati antara `EmptyPm` dan `PmMode` kosong. Idealnya
setiap passphrase membuka PM yang **fungsional penuh** (derivasi sub-vault decoy deterministik
per-passphrase). Minimal: buang badge READ-ONLY dan jangan pernah menonaktifkan aksi tambah/hapus.

---

### 🔴 PD-2 — Pesan "passphrase tidak dikenal" mengakui mekanisme decoy
**File:** `src/tui/pm.rs:61-63, 72-74`

```rust
app.set_notif_warn("Mode baca — passphrase tidak dikenal, tidak bisa tambah entri.");
```

**Dampak (A2):** Aplikasi secara eksplisit mengakui adanya konsep "passphrase dikenal vs tidak" —
langsung membocorkan bahwa yang ditampilkan adalah fallback decoy. Fatal untuk deniability.

**Rekomendasi:** Hapus seluruh teks yang menyebut "passphrase tidak dikenal"/"mode baca".
Gabungkan dengan PD-1.

---

### 🔴 DoS-1 — Buffering chunk file tak terbatas → OOM jarak jauh
**File:** `src/session/mod.rs:269-282`, `src/session/file_transfer.rs:42-44`

`TYPE_CHUNK` diterima tanpa validasi `idx < chunk_count`, tanpa batas jumlah entri HashMap, tanpa
cek akumulasi byte vs `total_bytes`:

```rust
let idx = u32::from_be_bytes([data[1], data[2], data[3], data[4]]);
let chunk = data[5..].to_vec();
state.receive_chunk(idx, chunk);   // HashMap tumbuh tak terbatas
```

Diperparah: `ft_deadline` dihitung dari `header.total_bytes` peer (`secs = 30 + total/10240`),
sehingga `total_bytes = u64::MAX` praktis menonaktifkan timeout penerimaan.

**Dampak (A5):** Peer terverifikasi (atau siapa pun bila fallback publik NET-3 aktif) mengirim
`FileHeader{total_bytes: u64::MAX, chunk_count: u32::MAX}` lalu membanjiri chunk berindeks unik →
proses OOM-killed → seluruh aplikasi mati.

**Rekomendasi:** Di sisi terima, sebelum buffering: tolak `idx >= chunk_count`; batasi total byte
& jumlah chunk terhadap header; **terapkan hard-cap absolut** (mis. `MAX_SEND_BYTES = 4 GiB`) yang
saat ini hanya divalidasi di sisi kirim; clamp `ft_deadline` ke nilai maksimum wajar.

---

### 🔴 DoS-2 — `Vec::with_capacity(total_bytes)` dikontrol peer → panic jarak jauh
**File:** `src/session/file_transfer.rs:52-53`

```rust
let mut data = Vec::with_capacity(self.header.total_bytes as usize);
```

`total_bytes: u64` dari peer, tak divalidasi. `u64::MAX as usize` > `isize::MAX` → panic
"capacity overflow"; nilai besar lain → alokasi gagal → abort. Hanya butuh 2 frame
(`FileHeader{total_bytes:u64::MAX, chunk_count:0}` + `TYPE_END`).

**Rekomendasi:** Validasi `total_bytes` terhadap hard-cap sebelum alokasi; pakai kapasitas
`min(total_bytes, MAX_SEND_BYTES)` atau bangun tanpa pre-alokasi berbasis input peer.

---

### 🔴 LEAK-1 — Preview gambar menulis plaintext ke file temp disk
**File:** `src/tui/ui/image.rs:11-20` (dipicu `src/tui/chat.rs:442-445`, `src/tui/mod.rs:82-102`)

```rust
let Ok(mut tmp) = tempfile::NamedTempFile::new() else { return };
if tmp.write_all(data).is_err() { return }
let _ = viuer::print_from_file(tmp.path(), &cfg);
```

Opsi `[L] Lihat` menulis seluruh gambar terdekripsi ke `%TEMP%`/`/tmp`. `NamedTempFile` meng-unlink
saat drop, tetapi (a) data sudah menyentuh sektor fisik (dapat dipulihkan), (b) unlink tidak
menimpa isi, (c) jika proses mati di antara write & drop, file tertinggal.

**Rekomendasi:** Render tanpa menyentuh disk (API viuer berbasis buffer/`DynamicImage`, atau
protokol Kitty/Sixel langsung dari memori). Bila terpaksa file, gunakan tmpfs/`memfd` + overwrite
sebelum hapus. Zeroize `data`/`pending_image_render` setelah render (jalur `[L]` saat ini
melewatkan zeroize yang ada di jalur `[S]`/`[T]`).

---

### 🔴 LEAK-2 — Secret disalin ke clipboard sistem tanpa auto-clear
**File:** `src/tui/pm.rs:92, 103, 226`, `src/tui/contact.rs:44`

Password PM, username, dan **backup code 2FA** disalin ke clipboard sistem via `arboard`. Tidak
ada auto-clear, timeout, atau pengecualian clipboard-history. Di Windows masuk Clipboard History
(Win+V) & bisa sync cloud; dibaca aplikasi lain; bertahan setelah ALTER ditutup.

**Rekomendasi:** Auto-clear clipboard setelah 15–30 dtk & saat keluar/panic; set exclusion
clipboard-history/cloud (Windows: `ExcludeClipboardContentFromMonitorProcessing`). Untuk invite
(bukan rahasia, tapi men-deanonim: pubkey + onion) beri catatan risiko.

---

### 🔴 MEM-1 — `mlock` diterapkan sebelum `move` → SEC-04 tidak efektif
**File:** `src/tui/app.rs:296-297`, `src/tui/auth.rs:99-101`

```rust
let mut sk = SelfKeys { ... noise_sk, ... tor_client_auth_secret, ... };
platform::try_mlock(sk.noise_sk.as_mut_ptr(), 32);
platform::try_mlock(sk.tor_client_auth_secret.as_mut_ptr(), 32);
sk   // di-MOVE ke pemanggil → disimpan ke app.keys
```

`sk` di-*return by value* lalu ditempatkan ke `app.keys`; array `[u8;32]` disalin (memcpy) ke
lokasi final sementara `mlock` menempel pada alamat stack lama. Secret hidup akhirnya berada di
alamat **tak terkunci** → tetap bisa di-swap ke disk. Pola sama pada `pm_key` (`auth.rs:99-101`).

> Catatan: `SelfKeys` **sudah** `ZeroizeOnDrop` (app.rs:25), jadi *wiping* saat drop benar; yang
> gagal adalah *pencegahan swap* (mlock). Keduanya properti terpisah.

**Rekomendasi:** Alokasikan secret pada alamat stabil sebelum mlock — `Box` lalu mlock pointer
heap **setelah** penempatan final di field `App`, atau pakai tipe locked-buffer (`memsec`/`secmem`/
`region`) yang tak pernah di-*move*.

---

### 🔴 NET-1 — mDNS menyiarkan identitas permanen + signature aplikasi ke LAN
**File:** `src/transport/lan.rs:21, 88-90`

Sebagai responder LAN, aplikasi mendaftarkan `_alter._tcp.local.` dengan TXT `fp=<hex Ed25519
lengkap>` — disiarkan multicast (UDP 5353) tanpa autentikasi.

**Dampak (A3):** `avahi-browse -a` / `tcpdump port 5353` merekam {aplikasi ALTER + fingerprint
identitas permanen + IP} tiap pengguna, tanpa interaksi. Fingerprint = identitas tetap (dipakai di
invite) → korelasi lokasi↔identitas lintas waktu/tempat. Kontradiktif dengan tujuan anti-forensik.

**Rekomendasi:** Jangan siarkan identitas permanen — pakai token ephemeral yang hanya bisa
dicocokkan kontak (mis. turunan dari shared secret/PSK per sesi). Hindari tipe service ber-brand;
jadikan discovery LAN **opt-in default OFF**; peringatkan bahwa LAN membocorkan kehadiran lokal.
*(Positif: `safe_label` mencegah hostname OS bocor — pertahankan.)*

---

### 🔴 NET-2 — obfs4/lyrebird dideteksi tapi tak pernah dipakai (rasa aman palsu)
**File:** `src/transport/obfs4.rs:51-82` (deteksi), `src/tui/ui/main.rs:164` (badge),
`src/transport/tor.rs:76-87` (bootstrap tanpa bridge/PT)

`detect()` mencari biner PT di PATH; hasilnya **hanya** dipakai untuk merender badge
" lyrebird "/" obfs4 ". Biner tak pernah dieksekusi, dan `TorClientConfig` tak mengonfigurasi
bridge/pluggable transport apa pun.

**Dampak (A4):** User di jaringan tersensor melihat badge dan menyimpulkan traffic Tor-nya
tersamarkan, padahal koneksi Tor polos — DPI dapat mendeteksi/blok/menandai. Indikator menyesatkan
pada alat anti-sensor bisa berujung bahaya nyata.

**Rekomendasi:** Wire PT sungguhan ke arti (konfigurasi bridge + managed transport), **atau**
jujurkan badge ("PT terpasang — belum aktif") dan jangan menampilkannya sebagai jaminan
obfuscation sampai benar-benar aktif.

---

### 🔴 CFG-1 — `FS_MISTRUST_DISABLE_PERMISSIONS_CHECKS` dimatikan di semua platform
**File:** `src/main.rs:359-363`

```rust
// Komentar mengklaim "di Windows", tapi kode berjalan TANPA cfg!(windows):
if std::env::var("FS_MISTRUST_DISABLE_PERMISSIONS_CHECKS").is_err() {
    std::env::set_var("FS_MISTRUST_DISABLE_PERMISSIONS_CHECKS", "true");
}
```

fs-mistrust milik arti memverifikasi bahwa direktori state/cache Tor (berisi **kunci privat onion
service & client-auth**) tidak dapat diakses user lain. Dimatikan tanpa syarat → di Linux/macOS
ALTER tak akan menolak walau `~/.alter/*-tstate` world-readable.

**Dampak (A1, multi-user Unix):** User lain di mesin sama membaca kunci privat onion → meniru
layanan onion korban.

**Rekomendasi:** Batasi ke `#[cfg(windows)]`. Di Unix biarkan fs-mistrust aktif dan buat direktori
dengan mode `0700` (vault `0600`).

---

### 🟠 DoS-3 — Tak ada timeout handshake (slowloris)
**File:** `src/session/mod.rs:106-110, 118-122`

`run_session` tak membungkus fase handshake dengan `tokio::time::timeout`. Peer yang membuka
koneksi lalu diam menahan task + buffer (`buf` = 64 KB+, `scratch` = 64 KB) selamanya; banyak
koneksi menahan = slowloris. Active loop juga tanpa idle-timeout (kecuali file transfer).

**Rekomendasi:** Bungkus handshake dengan timeout; tambah idle-timeout & batas sesi bersamaan.

---

### 🟠 NET-3 — `authorized_keys` kosong → descriptor onion publik diam-diam
**File:** `src/transport/tor.rs:210-223`; pemanggil `src/main.rs:267`, `src/tui/contact.rs:87-91`

Restricted discovery hanya aktif bila daftar kunci tak kosong. `alter id` selalu memakai `&[]`
(publik), dan user baru tanpa kontak ber-cap juga menghasilkan daftar kosong → descriptor
dipublish publik ke HSDir tanpa peringatan (oracle kehadiran; menghilangkan proteksi SEC-13).

**Rekomendasi:** Jangan turun diam-diam ke publik. Peringatkan keras / tunda launch service sampai
ada ≥1 kontak berkunci; untuk `alter id`, ambil alamat tanpa mempublish descriptor bila mungkin.

---

### 🟠 NET-4 — Accept loop onion tak terbatas → DoS & queue poisoning
**File:** `src/transport/tor.rs:179-192` (produsen), `src/transport/mod.rs:151-157` (konsumen sekali-pakai)

Setiap rendezvous di-`accept` tanpa syarat lalu didorong ke `mpsc::unbounded_channel` — tanpa cap/
rate-limit. Konsumen hanya menarik **satu** stream per `establish`. Musuh bisa (a) membanjiri
sirkuit → memori/circuit exhaustion, atau (b) menaruh stream sampah lebih dulu di antrean sehingga
koneksi sah gagal (`IdentityMismatch`) berulang.

**Rekomendasi:** Pakai `mpsc::channel(N)` kecil + drop kelebihan; rate-limit; jalankan handshake +
verifikasi identitas **di dalam accept task** agar hanya peer terverifikasi yang diantre.

---

### 🟠 NET-5 — Mode Auto dahulukan LAN walau niatnya Tor
**File:** `src/transport/mod.rs:121-136`

Meski Tor tersedia & dimaksudkan sebagai transport anonim, Auto tetap mencoba LAN dulu (3 dtk) →
setiap membuka room, responder mem-broadcast identitas via mDNS (lihat NET-1).

**Dampak (A3):** User memakai Tor untuk anonimitas justru menyiarkan {ALTER + fingerprint + IP LAN}
ke jaringan lokal tiap koneksi.

**Rekomendasi:** Pemilihan transport eksplisit; bila user memilih Tor/anonim, jangan menyentuh LAN.

---

### 🟠 NET-6 — `bind(0.0.0.0)` + "koneksi pertama menang"
**File:** `src/transport/mod.rs:188, 209`

`TcpListener::bind(("0.0.0.0", port))` mengekspos listener ke **semua** interface (termasuk publik/
VPN), dan hanya satu `accept()` → penyerang yang menyambung lebih dulu "memenangkan" slot; handshake
gagal (fail-closed) namun room gagal total → DoS ketersediaan mudah dipicu di LAN.

**Rekomendasi:** Bind ke IP LAN spesifik; loop `accept` sampai handshake sah; timeout/rate-limit.

---

### 🟠 MEM-2 — Kegagalan mlock/VirtualLock ditelan diam; cakupan anti-dump terbatas
**File:** `src/platform.rs:52-58, 71-78, 92-96`

Semua hasil `mlock`/`madvise`/`VirtualLock` di-`let _ =` (dibuang). Bila gagal (RLIMIT_MEMLOCK,
container tanpa CAP_IPC_LOCK, privilege Windows) tak ada peringatan → user yakin terkunci padahal
tidak. `MADV_DONTDUMP` hanya Linux; macOS/Windows tak menonaktifkan core/crash dump → secret bisa
masuk dump.

**Rekomendasi:** Kembalikan status; tampilkan indikator non-sensitif ("mem-lock: OFF") saat gagal.
macOS: `setrlimit(RLIMIT_CORE,0)`; Windows: nonaktifkan WER/crash dump proses.

---

### 🟠 ZERO-1..4 — Gap zeroization sistemik
- **ZERO-1** (`src/tui/app.rs:83-88`, `auth.rs:39,139-142`, `main.rs:178-183`): passphrase
  `String` tumbuh `push(c)` per ketik → realokasi meninggalkan fragmen passphrase parsial di heap
  yang tak dinolkan. → Alokasikan kapasitas tetap di awal / gunakan secure-string.
- **ZERO-2** (`src/tui/types.rs:120`, `vault.rs:338`, `tui/pm.rs:381-386`): PM key `[u8;32]`
  disalin keluar dari `Zeroizing` di beberapa hop tanpa dinolkan. → Bawa sebagai `Zeroizing<[u8;32]>`
  dan pinjam by-reference.
- **ZERO-3** (`src/session/mod.rs:235`): `let mut pt = vec![0u8; n]` (semua teks + chunk file
  lewat sini) di-drop tanpa zeroize. → `Zeroizing<Vec<u8>>`.
- **ZERO-4** (`src/session/file_transfer.rs:54-62`): pada jalur sukses, tiap `chunk` di-`remove`
  lalu disalin ke `data` dan di-drop **tanpa** zeroize (Drop hanya membersihkan sisa di map). →
  `chunk.zeroize()` setelah disalin.

---

### 🟠 PW-1..3 — Panic-wipe (SEC-11) tidak menyeluruh
**File:** `src/tui/mod.rs:257-285`, `src/tui/chat.rs:227-255`, `src/identity/pm.rs:28-58`

- **PW-1:** `app.messages.clear()` / `app.input.clear()` hanya set len=0 — **isi plaintext chat &
  pesan yang sedang diketik tidak dinolkan**; `entry.codes` (backup code 2FA) tak di-zeroize dalam
  loop wipe. Bertentangan dengan janji onboard "pesan tidak tersimpan di mana pun".
- **PW-2:** `start_connection` menyalin `noise_sk`/`tor_client_auth_secret` ke variabel biasa lalu
  `move` ke task async; panic-wipe hanya `h.abort()` (kooperatif, tak menolkan). Salinan di
  task/snow tetap ada.
- **PW-3:** `PmEntry`/`BackupCode`/`PmStore` hanya `derive(Zeroize)` (bukan `ZeroizeOnDrop`), dan
  `app.messages` `String` biasa → panic Rust nyata (unwind) tidak menghapusnya; tak ada
  `panic::set_hook` wipe. Bila kelak `panic = "abort"`, **tidak ada** Drop yang jalan.

**Rekomendasi:** Zeroize eksplisit `ChatLine.text`, `app.input`, `entry.codes[].code`; jadikan
tipe PM `ZeroizeOnDrop`; pasang `panic::set_hook`; pertahankan `panic = "unwind"` + tipe
ber-drop-zeroize menyeluruh; jangan pindah ke `abort` tanpa hook.

---

### 🟡 Low / Info (ringkas)
- **L-01** (`src/crypto/padding.rs:21`): `(data.len() as u16)` truncate bila `data.len() > 65535` →
  `unpad` mengembalikan data terpotong. Saat ini tak tereksploitasi (chunk 60 KB & `write_frame`
  menolak >64 KB), tapi rapuh. → `debug_assert!`/return error bila `data.len() > u16::MAX`.
- **L-02** (`src/main.rs:170-172`): `ALTER_PASSPHRASE` env terbaca di `/proc/<pid>/environ`,
  diwariskan ke anak. → dokumentasikan risiko; `remove_var` segera setelah dibaca.
- **L-03** (`src/transport/tor.rs`, `lan.rs`): `Error::Tor(e.to_string())` dst. meneruskan path
  state/cache internal ke UI/stderr. → petakan ke pesan generik.
- **L-04** (`src/tui/mod.rs:361-363`): hotkey panic bergantung `Char('X')` + CONTROL; sebagian
  terminal melaporkan berbeda → wipe darurat diam-diam gagal. → terima `'x'`/`'X'`, longgarkan SHIFT.
- **L-05** (`src/transport/obfs4.rs:63-79`): `detect()` ambil match pertama di PATH + hanya
  `is_file()`; bila kelak dieksekusi, rentan PATH-hijack/TOCTOU (khususnya Windows). → resolusi ke
  path absolut tepercaya + verifikasi sebelum spawn.
  *(Re-verifikasi 5 Jul 2026, menuju rilis 1.0: masih LATEN — `grep -rn "Command::new" src/`
  nol hasil di seluruh codebase; `obfs4_status`/`detect()` hanya dipakai untuk `badge_label()` di
  `tui/ui/main.rs:173`, tidak pernah untuk spawn proses. Tetap wajib ditinjau ulang saat integrasi
  PT v2 benar-benar mengeksekusi biner — lihat PLAN-RELEASE-v1.0.0.md WS-4.)*
- **L-06** (`src/contacts/mod.rs:59-74,140-148`; `vault.rs:204-206`): KDF kontak/onion memakai
  raw-hash `BLAKE2s(secret || context)` (aman dari length-extension, tapi bukan HKDF baku); vault
  ditulis tanpa mode `0600` & tanpa atomic write (temp+rename). → gunakan HKDF/keyed-BLAKE2;
  set permission & tulis atomik.
- **PROC-1** (`src/main.rs:373-376`, `platform.rs`): `--process-name` mengubah `comm`/judul konsol,
  tetapi `/proc/<pid>/cmdline` tetap menampilkan argumen asli **termasuk flag `--process-name`**;
  Windows hanya judul konsol (bukan nama image Task Manager). → timpa `argv` bila ingin sembunyi
  dari `ps`; dokumentasikan batasan.

---

## 4. Temuan Positif (pertahankan)

- **Autentikasi fail-closed benar.** Responder memverifikasi `remote_static` == kontak
  (`session/mod.rs:124-130`, `Error::IdentityMismatch`); produksi selalu memanggil `run_session`
  dengan `Some(peer_pk)` (`tui/chat.rs:249`). Tidak ada auth-bypass; jalur `None` hanya test.
- **Handshake state-machine bersih.** Active loop hanya dimasuki setelah `into_transport()`; frame
  tak dikenal diabaikan (forward-compat); dekripsi/padding gagal → `break` (fail-closed).
- **Framing anti-DoS length-prefix.** `u16` + cek `len > buf.len()` + `write_frame` cek sebelum
  cast → tak ada alokasi dikontrol penyerang / truncation (`transport/frame.rs`).
- **Vault v2 indistinguishable.** 4096 B tetap, tanpa magic bytes, dua salt independen, kedua KDF
  Argon2id **selalu** dijalankan (anti-timing pada level KDF), padding CSPRNG.
- **Disiplin ZeroizeOnDrop** pada `KeyBundle`/`IdentityKey`/`NoiseKey`/`SelfKeys`.
- **Error unseal ambigu** (anti-oracle passphrase) — `error.rs`.
- **Sanitasi path traversal** file diterima: `Path::file_name()` + buang control/NUL + batas 200
  char + prefiks timestamp (`tui/chat.rs:609-621`).
- **SHA-256 diverifikasi in-memory sebelum menyentuh disk**; tak ada auto-save; zeroize saat chunk
  hilang / SHA mismatch.
- **Library matang & versi wajar:** chacha20poly1305 0.10.1 (NCC-audited), argon2 0.5.3,
  ed25519-dalek 2.2, x25519-dalek 2.0.1, zeroize 1.9, arti 0.43 (di-pin).

---

## 5. Rekomendasi Pengembangan (prioritas)

### P0 — Wajib sebelum klaim "anti-forensik" (tutup Critical/High)
1. **Perbaiki deniability end-to-end (AF-1, AF-2, PD-1, PD-2).** Container data tunggal di volume
   terenkripsi / nama generik; re-randomize seluruh vault tiap tulis (atomik); setiap passphrase
   membuka PM fungsional; buang semua indikator/pesan yang membocorkan slot tersembunyi.
2. **Tutup DoS file transfer (DoS-1, DoS-2, DoS-3).** Validasi `total_bytes`/`chunk_count`/`idx` &
   hard-cap di sisi terima; clamp deadline; timeout handshake.
3. **Hentikan kebocoran plaintext ke disk/clipboard (LEAK-1, LEAK-2).** Render gambar in-memory;
   auto-clear clipboard + exclusion history.
4. **Perbaiki SEC-04 (MEM-1) & CFG-1.** mlock pada alamat stabil; batasi disable fs-mistrust ke
   Windows + set permission dir.
5. **Jujurkan lapisan jaringan (NET-1, NET-2).** LAN opt-in + identitas ephemeral; PT sungguhan
   atau badge jujur.

### P1 — Pengerasan
6. Zeroize menyeluruh (ZERO-1..4) + panic-wipe menyeluruh + `panic::set_hook` (PW-1..3);
   tipe PM `ZeroizeOnDrop`.
7. Restricted discovery: jangan fallback publik diam-diam (NET-3); rate-limit accept loop +
   verifikasi in-accept (NET-4); bind spesifik + accept-loop (NET-6); transport eksplisit (NET-5).
8. mlock status-aware + anti-coredump lintas platform (MEM-2).

### P2 — Proses & kualitas rekayasa
9. **Tambah CI test/keamanan.** Saat ini `.github/workflows/` hanya `release.yml` — tak ada
   `cargo test`/`clippy`/`cargo audit`/`cargo deny` di PR (config `.cargo/audit.toml` sudah ada
   tapi tak dijalankan otomatis). Tambah workflow CI yang menjalankan test (63/63), clippy `-D
   warnings`, dan `cargo audit`/`deny` pada tiap push/PR.
10. Fuzzing target parser tepercaya-rendah: `decode_invite`, `deserialize_contacts`,
    `padding::unpad`, `FileHeader`/`PmStore` deserialization (`cargo-fuzz`).
11. Perbaiki L-01..L-06 & PROC-1; dokumentasikan batasan model ancaman secara eksplisit di README
    (mis. "deniability mensyaratkan volume terenkripsi", "LAN membocorkan kehадiran").
12. Pertimbangkan audit eksternal `snow` / protokol Noise (R-06 acknowledged) sebelum rilis 1.0.

---

## 6. Metodologi & Batasan

Telaah kode statik manual atas seluruh `src/` + tiga sub-audit paralel terfokus (transport,
session/file-transfer, TUI/anti-forensik). **Tidak** dilakukan: dynamic testing, fuzzing, analisis
biner rilis, uji timing empiris, atau review dependensi transitif mendalam. Temуan berbasis
pembacaan kode pada commit `3301eaa` (v0.5.2). Severity dikalibrasi terhadap model ancaman
anti-forensik yang dinyatakan proyek; beberapa temuan (mis. AF-1) berdampak jauh lebih rendah bila
model ancaman hanya kerahasiaan-data biasa.
