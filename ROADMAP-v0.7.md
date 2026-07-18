# Roadmap v0.7 — M7 / M8 / M9 / M10

> **Base:** [PRD-alter-v0.7.md](PRD-alter-v0.7.md) · [PLAN-IMPLEMENTASI-v0.7.md](PLAN-IMPLEMENTASI-v0.7.md)
> **Tanggal:** 17 Juli 2026 · **Update M10:** 18 Juli 2026
> Penomoran milestone melanjutkan histori README (M0–M6 + FT selesai per v0.6.1).

---

## Gambaran Rilis

> **Status 18 Jul 2026:** M7, M8, M9, dan **M10** kini **selesai diimplementasikan**. M10
> semula "probe manual, kondisional" — setelah riset OQ-2 (API arti) terjawab negatif, isinya
> diganti total menjadi presence derivat + drain stream basi (lihat PRD Bagian 5.4, PS-D06/
> PS-D07). Seluruh test + clippy hijau (121/121); acceptance criteria tercentang kecuali
> CX-AC-01/05 dan M10-AC-09 yang menunggu **uji manual dua mesin** di jaringan Tor nyata.

| Milestone | Isi | Rilis | Status |
|---|---|---|---|
| M7 | Versioning (VER) | v0.7.0 | ✅ Selesai (17 Jul 2026) |
| M8 | Transparansi & percepatan koneksi (CX) | v0.7.0 | ✅ Kode selesai; uji manual dua mesin pending |
| M9 | Presence pasif terbatas (PS Tier 1) | v0.7.0 | ✅ Selesai (17 Jul 2026) |
| M10 | Presence derivat dial-vs-handshake + drain stream basi | v0.7.1 | ✅ Kode selesai (18 Jul 2026); uji manual dua mesin pending |

M7 semula boleh dirilis terpisah sebagai patch v0.6.2; pada praktiknya M7–M9 selesai dalam satu sesi kerja sehingga digabung ke v0.7.0 — keputusan rilis, bukan keputusan desain. M10 dirilis terpisah (v0.7.1) karena disusun ulang setelah v0.7.0 sudah "selesai" secara scope semula.

---

## M7 — Versioning

**Cakupan:** `VERSION` di `src/lib.rs`; `--version`/`-V`; versi di `--help`, `alter id`, splash, onboarding; README.

**Kriteria selesai:**
- [x] VER-AC-01 s/d VER-AC-05 (PRD v0.7 Bagian 8) terpenuhi.
- [x] Verifikasi binary (debug build, Windows): `--version`/`-V` cetak `alter 0.7.0` exit 0; `--help` memuat versi. Splash/onboard diverifikasi lewat kode + review (uji visual ikut sesi uji manual M8).
- [x] Rilis: bump `Cargo.toml` → v0.7.0 (digabung, bukan v0.6.2), changelog README. Tag dibuat saat rilis oleh maintainer.

---

## M8 — Transparansi & Percepatan Koneksi

**Cakupan:** kanal progress `EstablishPhase` dari `establish()` → status room granular (fase + elapsed); cap backoff dial Tor 30s→15s; badge Tor jujur (`PUBLISHING` bila OQ-1 positif, hint descriptor bila negatif).

**Gerbang masuk:** ✅ riset OQ-1 selesai — **positif** (`status_events()` tersedia di tor-hsservice 0.43); jalur badge utama `PUBLISHING` diimplementasikan, hint popup invite ikut ditambahkan.

**Kriteria selesai:**
- [x] CX-AC-02/03/04/06 terpenuhi (test + review diff: tidak ada konstanta locked CX-D01 yang berubah). CX-AC-01/05 terpasang di kode, centang final lewat uji dua mesin di bawah.
- [ ] Uji dua mesin (bukan loopback), skenario wajib:
  1. **Cold start dua sisi** — kedua user buka app + masuk room dalam 1 menit pertama: status harus menunjukkan fase yang benar sepanjang jalan (LINKING → [PUBLISHING] → dial percobaan-N → Handshaking → Open), tanpa pernah tampak "diam tanpa penjelasan" > 5 detik.
  2. **Reconnect hangat** — kedua proses sudah lama jalan: koneksi ulang harus Open dalam hitungan detik (memastikan tidak ada regresi kecepatan dari perubahan ini).
  3. **Satu sisi belum siap** — hanya satu user masuk room: sisi initiator menampilkan hitungan percobaan yang terus berjalan sampai deadline 300s, lalu error yang bisa dipahami.
- [x] Test unit baru: urutan backoff (2,4,8,15,15,…) + `establish()` dengan progress receiver di-drop — `tor_dial_backoff_sequence_caps_at_15s`, `establish_succeeds_with_dropped_progress_receiver`.
- [x] Test & asersi lama tidak dimodifikasi (CX-AC-06) — seluruh suite hijau.
- [x] Rilis: bagian dari v0.7.0.

**Non-goal M8 (pengingat):** tidak ada perubahan handshake, tidak ada prefetch/traffic spekulatif, tidak ada pemangkasan timeout keamanan. "Lebih cepat" di M8 artinya: deteksi kesiapan lebih rapat (backoff cap) + ekspektasi user yang benar — bukan jalur kripto yang dipangkas.

---

## M9 — Presence Pasif Terbatas (Tier 1)

**Cakupan:** `presence: HashMap<fp, PresenceInfo>` RAM-only di `App`; update dari event sesi existing (`Active`/`PeerLeft`/`Closed`); indikator `●` / `◌ N mnt` / polos di daftar kontak; pembaruan THREAT-MODEL.md; README.

**Batas keras (dari keputusan locked PRD):** nol kanal jaringan baru (PS-D01), nol persist ke disk (PS-D04), tanpa status "sibuk/di-room-lain" (PS-D03 — ditolak permanen).

**Kriteria selesai:**
- [x] PS-AC-01 s/d PS-AC-05 terpenuhi (termasuk THREAT-MODEL.md diperbarui bersamaan).
- [ ] Uji manual: sesi dibuka-ditutup dengan satu kontak → indikator berubah sesuai; restart app → semua indikator kembali kosong; panic-wipe → map dibersihkan. (Digabung ke sesi uji dua mesin M8.)
- [x] Review diff: perubahan presence tidak menyentuh `src/transport/` dan tidak mengubah format file kontak.
- [x] Rilis: bagian dari v0.7.0.

---

## M10 — Presence Derivat Dial-vs-Handshake + Drain Stream Basi

> **Riwayat:** milestone ini semula "Probe Presence Manual" (tombol per-kontak → satu percobaan
> jangkauan on-demand), diblokir gerbang OQ-2/OQ-3. Riset OQ-2 (18 Jul 2026) terjawab **negatif**
> — arti-client 0.43 tidak mengekspos API "resolve descriptor tanpa rendezvous"; satu-satunya
> jalur publik (`TorClient::connect()`) selalu melakukan rendezvous penuh. Probe manual dengan
> demikian **dibatalkan permanen** (bukan ditunda) — nilainya (menjawab "app-nya nyala?") kini
> didapat lewat cara yang sama sekali tidak menambah traffic: membaca hasil percobaan koneksi yang
> memang dilakukan user saat menekan Enter. Lihat PRD v0.7 Bagian 5.4 dan 6 (opsi E) untuk analisis
> lengkap.

**Cakupan (isi baru):**
1. **Drain stream basi** (`src/transport/mod.rs`: `first_byte_within`, `PrefixedStream`,
   `tor_accept_live`) — padanan `accept_live` (NET-6) untuk jalur Tor. Menjawab OQ-3 sekaligus
   menutup risiko queue-poisoning yang sudah terdokumentasi sejak PRD draft (Bagian 3.3): stream
   bangkai di antrian `INCOMING_QUEUE_CAP=8` tidak lagi diserahkan ke handshake.
2. **Presence derivat** (`PresenceKind::DeviceReachable`) — dial Tor sukses sebagai initiator
   dicatat sebagai "perangkat peer terlihat aktif", ditampilkan `· on N mnt` di daftar kontak.
3. **Pesan handshake-sunyi spesifik** — `Error::HandshakeTimeout` baru (lokal, tidak dikirim ke
   peer) dibedakan dari `ConnectionClosed`; UI menampilkan "perangkat online, dia belum membuka
   room" alih-alih error generik, hanya bila ada bukti (`hs_tor_initiator`).

**Batas keras (tetap berlaku, sama seperti M9):** nol kanal jaringan baru — kedua fungsi transport
baru hanya MEMBACA stream yang sudah ada di antrian, tidak pernah memanggil `connect()`/dial
tambahan (M10-AC-07). Tidak ada polling. Tidak ada persist ke disk.

**Kriteria selesai:**
- [x] M10-AC-01 s/d M10-AC-08 (PRD v0.7 Bagian 8) terpenuhi — test unit baru, review diff konstanta
      locked, review diff nol call-site transport baru, suite penuh 121/121.
- [ ] M10-AC-09 — uji manual dua mesin: skenario "A dial ke B yang app-nya jalan tapi belum buka
      room" → pesan spesifik muncul ≤15 detik (bukan 120s), dan begitu B menekan Enter, A yang
      masih menunggu langsung tersambung tanpa perlu retry manual (bukti efek samping drain
      stream — lihat PRD 5.4.1). Digabung ke sesi uji manual M8 (ROADMAP ini, bagian M8).
- [x] Rilis: `Cargo.toml` → v0.7.1.

**Non-goal M10 (pengingat):** tidak ada tombol "cek kontak ini" baru di UI — semua sinyal pasif,
lahir dari aksi yang sudah ada (menekan Enter ke kontak). Tidak ada status "sedang di room dengan
siapa" — itu tetap PS-D03, ditolak permanen terlepas dari perubahan M10.

---

## Ketergantungan Antar-Milestone

```
M7 ──────────────► rilis v0.7.0 (digabung, bukan v0.6.2 terpisah)

riset OQ-1 (positif)
        │
M8 inti ┴─► M8 badge (jalur PUBLISHING) ──► rilis v0.7.0
                                        ┌──►
M9 (setelah M8, hindari konflik chat.rs/app.rs) ──► rilis v0.7.0

riset OQ-2 (negatif) + OQ-3 (terjawab) ──► M10 diisi ulang (presence derivat + drain stream)
                                                    │
                                                    ▼
                                            rilis v0.7.1

Uji manual dua mesin (CX-AC-01/05 + M10-AC-09) — SATU sesi gabungan, belum dijalankan.
```

Definisi "v0.7 selesai": M7+M8+M9+M10 dirilis, semua acceptance criteria PRD v0.7 tercentang KECUALI item yang eksplisit menunggu uji manual dua mesin, THREAT-MODEL.md dan README selaras dengan implementasi, dan status M7–M10 ditambahkan ke tabel milestone README.
