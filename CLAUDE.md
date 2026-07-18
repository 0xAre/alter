# CLAUDE.md — Panduan Pengembangan ALTER

Chat P2P terenkripsi end-to-end di terminal, tanpa server. Rust, TUI ratatui, transport
LAN (mDNS+TCP) ∥ Tor onion service (arti-client, embedded). Bahasa proyek: Indonesia
(komentar kode, dokumen, pesan UI); istilah teknis tetap Inggris.

## Perintah

```bash
cargo build                        # debug build (build pertama lama: arti + sqlite bundled dari source)
cargo test                         # suite penuh (~7 mnt — ada stress test Argon2)
cargo test --lib transport         # subset cepat per modul
cargo clippy --all-targets -- -D warnings   # wajib bersih (CI menegakkan)
cargo run -- --listen 9876 --offline        # instance responder lokal (testing)
cargo run -- --dial 127.0.0.1:9876 --offline --vault /tmp/b.key   # instance kedua
```

Catatan mesin dev saat ini: drive E: sempit — build dengan `CARGO_PROFILE_DEV_DEBUG=0`
dan `CARGO_INCREMENTAL=0` untuk menghemat puluhan GB artefak; `cargo clean` aman
(cache regenerable) bila disk penuh.

## Peta arsitektur (yang tidak terbaca dari nama file)

- `main.rs` = binary tipis: parser CLI **manual tanpa clap** (keputusan locked, demi
  ukuran binary) + wiring; semua logika di lib (`lib.rs`). Versi rilis: `alter::VERSION`
  (satu-satunya sumber; jangan hardcode angka versi di mana pun).
- `transport::establish()` me-race LAN ∥ Tor paralel (`tokio::select!`); melaporkan
  `EstablishPhase` ke UI via channel opsional — emisi WAJIB fire-and-forget tanpa
  `.await` agar timing race tidak berubah.
- `session::run_session()` = handshake Noise_IK 2-pesan lalu active loop frame bertipe
  (byte pertama plaintext = tipe: teks/capability/blur/file-transfer). Verifikasi
  identitas fail-closed (`Error::IdentityMismatch`).
- `TorContext` (transport/tor.rs): satu onion service persisten per identitas dengan
  restricted discovery (SEC-13) — hanya kontak ber-client-auth-key yang bisa resolve
  descriptor. `service_reachable()` (dari `status_events()` arti) membedakan "service
  launch" vs "descriptor ter-publish" — dasar badge LINKING → PUBLISHING → ONLINE.
- Jalur accept Tor responder WAJIB lewat `tor_accept_live()` (transport/mod.rs), bukan
  `TorContext::accept_timeout()` langsung — men-drain stream bangkai/diam sebelum
  diserahkan ke handshake (M10, padanan `accept_live`/NET-6 untuk LAN). `Error::
  HandshakeTimeout` (beda dari `ConnectionClosed`) menandai transport nyambung tapi
  peer tak pernah membalas — dasar presence derivat "perangkat online, belum buka
  room" tanpa probe/polling apa pun (arti-client 0.43 tak punya API cek-descriptor-
  tanpa-rendezvous, jadi probe manual dibatalkan permanen — lihat PRD v0.7 §5.4/§9).
- TUI: `tui/mod.rs` event loop + panic-wipe; `app.rs` seluruh state; `chat.rs` dkk.
  key handler; `tui/ui/` rendering murni `&App → widget`. Presence per kontak
  (`app.presence`) adalah RAM-only pasif — dilarang menambahkan kanal jaringan/polling
  untuk presence (keputusan locked PS-D01/PS-D03, lihat PRD v0.7 Bagian 6).
- Vault v3 (`identity/vault.rs`): 32 slot tanpa oracle — SETIAP passphrase membuka
  Password Manager fungsional; error dekripsi sengaja ambigu (`Error::Decryption`).

## Aturan yang tidak boleh dilanggar

1. **Fail closed** — keraguan autentikasi/verifikasi = putus koneksi.
2. **Zeroize** — secret pakai `ZeroizeOnDrop`/`Zeroizing`; `clear()` saja dilarang;
   state baru yang memuat plaintext/metadata sensitif WAJIB masuk jalur panic-wipe
   (`tui/mod.rs`, blok `should_panic_wipe`).
3. **Oracle safety** — error kripto ambigu; pesan error jangan bocorkan path/detail
   internal (pola L-03: map error lib eksternal ke pesan generik).
4. **Timeout keamanan locked** — `HANDSHAKE_TIMEOUT` 120s, `TOR_DIAL_TOTAL_TIMEOUT`/
   `TOR_ACCEPT_TIMEOUT` 300s, `ACCEPT_IDLE_TIMEOUT` 10s, `LAN_AUTO_TIMEOUT` 3s. Jangan
   diubah demi "kecepatan" (mitigasi DoS-3/NET-6).
5. **`derive_tor_client_auth_secret_seed` tetap raw-hash BLAKE2s** — mengubahnya
   memutus otorisasi semua kontak lama tanpa jalur migrasi (locked, THREAT-MODEL §4).
6. **Tanpa wordmark "ALTER" di layar TUI** — penyamaran (v0.6.0); angka versi polos boleh.
7. **Versi rilis tidak dikirim ke peer** (anti-fingerprinting); capability JSON punya
   versi protokolnya sendiri.
8. Baca [THREAT-MODEL.md](THREAT-MODEL.md) sebelum menyentuh crypto/transport — banyak
   "kekurangan" (tanpa pesan offline, tanpa presence broadcast) adalah desain sadar.

## Dokumen

PRD aktif: `PRD-alter-v0.7.md` (v0.2–v0.5 arsip keputusan yang tetap berlaku; v0.6
sengaja tidak ada). Eksekusi & risiko regresi: `PLAN-IMPLEMENTASI-v0.7.md`. Milestone:
`ROADMAP-v0.7.md` (M10 = probe presence, TERKUNCI di gerbang riset OQ-2/OQ-3 — jangan
dikerjakan tanpa itu). Jalan ke 1.0: `PLAN-RELEASE-v1.0.0.md` (pegang exit criteria §2,
tabel versinya sudah usang). Gaya dokumen: heading bernomor, "Keputusan Desain (Locked)"
dengan ID, acceptance criteria dengan catatan verifikasi, klaim kode diverifikasi ulang
ke baris aktual — jangan overclaim.

## Konvensi

- Commit: Conventional Commits, body menjelaskan WHY. Jangan commit/push tanpa diminta.
- Komentar kode menyimpan ID temuan/keputusan (SEC-13, NET-6, FT-AC-11, CX-D04, …) —
  pertahankan pola ini agar keputusan bisa dilacak balik ke dokumen.
- Test baru mengikuti pola existing: nama deskriptif panjang, integrasi lewat jalur
  jaringan nyata (loopback) bila menyentuh protokol, bukan cuma unit murni.
