# Roadmap v0.7 — M7 / M8 / M9 (+M10 kondisional)

> **Base:** [PRD-alter-v0.7.md](PRD-alter-v0.7.md) · [PLAN-IMPLEMENTASI-v0.7.md](PLAN-IMPLEMENTASI-v0.7.md)
> **Tanggal:** 17 Juli 2026
> Penomoran milestone melanjutkan histori README (M0–M6 + FT selesai per v0.6.1).

---

## Gambaran Rilis

> **Status 17 Jul 2026:** M7, M8, dan M9 **selesai diimplementasikan** (digabung ke satu
> rilis v0.7.0, sesuai opsi yang memang dibuka di bawah). Seluruh test + clippy hijau;
> acceptance criteria tercentang di PRD kecuali CX-AC-01/05 yang menunggu **uji manual
> dua mesin** (skenario di bagian M8). M10 tetap belum dijadwalkan (gerbang OQ-2/OQ-3).

| Milestone | Isi | Rilis | Status |
|---|---|---|---|
| M7 | Versioning (VER) | v0.7.0 | ✅ Selesai (17 Jul 2026) |
| M8 | Transparansi & percepatan koneksi (CX) | v0.7.0 | ✅ Kode selesai; uji manual dua mesin pending |
| M9 | Presence pasif terbatas (PS Tier 1) | v0.7.0 | ✅ Selesai (17 Jul 2026) |
| M10 | Probe presence manual on-demand | **Kondisional — belum dijadwalkan** | ⏸ Menunggu riset OQ-2/OQ-3 |

M7 semula boleh dirilis terpisah sebagai patch v0.6.2; pada praktiknya M7–M9 selesai dalam satu sesi kerja sehingga digabung ke v0.7.0 — keputusan rilis, bukan keputusan desain.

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

## M10 — Probe Presence Manual (kondisional, TIDAK dijadwalkan)

**Ide:** tombol pada kontak → satu percobaan jangkauan on-demand → hasil ephemeral (`● terjangkau` / `○ tak terjangkau saat ini`). Tanpa polling, tanpa penyimpanan.

**Gerbang masuk (semua wajib, urut):**
1. **OQ-2 terjawab** — ada/tidaknya API arti untuk resolve descriptor tanpa rendezvous. Bila TIDAK ada: probe = rendezvous penuh yang meninggalkan jejak connect di peer + berinteraksi dengan antrian accept → lanjut ke gerbang 2 dengan skeptisisme tinggi; pertimbangkan membatalkan M10 sama sekali.
2. **OQ-3 terjawab** — desain drain stream Tor basi di responder (padanan `accept_live` untuk `accept_timeout`) selesai dan di-review; tanpa ini, probe siapa pun bisa meracuni `establish()` responder (stream mati di antrian `INCOMING_QUEUE_CAP=8` → handshake EOF → sesi gagal).
3. **Review threat model tertulis** — probe menghasilkan lookup HsDir per aksi user; evaluasi apakah itu dapat diterima, dan apakah peer perlu/boleh tahu sedang di-probe.

**Kriteria selesai:** didefinisikan ulang setelah gerbang 1–3 lewat — jangan menulis acceptance criteria untuk desain yang belum diputuskan.

**Catatan berdiri sendiri:** hasil OQ-3 (drain stream basi) layak diangkat sebagai item hardening terpisah meskipun M10 dibatalkan — masalah antrian teracuni secara teoretis bisa terjadi hari ini tanpa fitur probe (kontak yang batal connect meninggalkan stream mati di antrian).

---

## Ketergantungan Antar-Milestone

```
M7 ──────────────► rilis v0.6.2 (independen penuh)

riset OQ-1 (0.5 hari, paralel)
        │
M8 inti ┴─► M8 badge (jalur sesuai OQ-1) ──► rilis v0.7.0
                                        ┌──►
M9 (setelah M8 merge, hindari konflik chat.rs/app.rs)

riset OQ-2 + OQ-3 (kapan saja) ──► go/no-go M10 (di luar v0.7)
```

Definisi "v0.7 selesai": M7+M8+M9 dirilis, semua acceptance criteria PRD v0.7 tercentang, THREAT-MODEL.md dan README selaras dengan implementasi, dan status M7–M9 ditambahkan ke tabel milestone README.
