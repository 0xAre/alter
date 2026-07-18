# PRD: ALTER — Transparansi Koneksi, Versioning, & Presence Terbatas

> **Status dokumen:** Draft v0.7 — Finalized (open questions ditandai eksplisit di Bagian 9)
> **Tanggal v0.7:** 17 Juli 2026
> **Base dokumen:** PRD-alter-v0.5.md (semua keputusan v0.4/v0.5 tetap berlaku)
> **Catatan penomoran:** Nomor PRD v0.6 sengaja dilewati — rilis aplikasi v0.6.0/v0.6.1
> (perbaikan UX chat & optimasi koneksi) dikerjakan tanpa PRD tersendiri. PRD ini
> melanjutkan seri dokumen (terakhir v0.5) sekaligus selaras dengan target rilis
> aplikasi **v0.7.0**, supaya nomor PRD dan nomor rilis tidak saling silang lagi.

---

## 1. Konteks & Motivasi

ALTER v0.6.1 sudah menyelesaikan M0–M6 + FT-01. Tiga masalah berikut muncul dari penggunaan nyata:

1. **CX — Koneksi antar-peer terasa lambat.** Saat dua peer sama-sama masuk room, status "connected" tidak langsung muncul. Hasil telusur kode (Bagian 3) menunjukkan mayoritas delay adalah **karakteristik jaringan Tor yang wajar** (publikasi descriptor onion 1–2 menit pada first-connect) — tetapi UI menyembunyikan semua tahapan itu di balik satu spinner statis, sehingga tunggu yang wajar *terasa* seperti macet. Ada juga satu kebohongan UI nyata: badge `◉ ONLINE` menyala begitu `launch_service()` return, padahal descriptor belum tentu selesai ter-publish — user menekan Enter terlalu dini dan dial pertama pasti gagal.
2. **VER — User tidak tahu memakai versi berapa.** `Cargo.toml` punya `version = "0.6.1"` tapi nol pemakaian `env!("CARGO_PKG_VERSION")` di `src/` (diverifikasi via grep, 17 Jul 2026). Tidak ada flag `--version`, tidak ada tampilan versi di TUI. Menyulitkan laporan bug dan verifikasi hasil update installer.
3. **PS — Usulan status online granular per peer.** Daftar kontak tidak punya indikator online/offline. Usulan user: bedakan "online-tersedia" vs "online-sedang-di-room-lain". Usulan ini **bertabrakan langsung** dengan open risk terdokumentasi R-05 (online presence leak — full Gosling deferred ke v2, lihat THREAT-MODEL.md Bagian 3) dan harus dibatasi secara sadar, bukan diimplementasikan mentah-mentah.

> **Prinsip panduan v0.7:** Perbaiki *persepsi* dengan kejujuran (tampilkan apa yang sungguh terjadi), bukan dengan mengorbankan jaminan keamanan. Tidak ada satu pun timeout keamanan, langkah handshake Noise_IK, atau properti anonimitas Tor yang boleh dilemahkan demi "terasa cepat".

**Tidak termasuk v0.7:** full Gosling architecture (tetap deferred — R-05), offline messaging / store-and-forward (bertentangan dengan Room-Bound Sync), presence broadcast otomatis dalam bentuk apa pun, perubahan protokol handshake.

---

## 2. Scope v0.7

| Item | Status | Catatan |
|---|---|---|
| CX-1: Progress granular saat membangun koneksi (fase LAN/Tor, percobaan ke-N, elapsed) | ✅ In scope | Kanal event baru dari `transport::establish()` ke TUI. |
| CX-2: Badge Tor jujur — bedakan "service launched" vs "descriptor published" | ✅ In scope | Bergantung OQ-1 (API arti). Bila API tak tersedia → fallback hint teks, bukan heuristik bohong. |
| CX-3: Rapatkan cap backoff dial Tor (30s → 15s) | ✅ In scope | Keputusan eksplisit CX-D04 — bukan timeout keamanan, deadline total tidak berubah. |
| VER-1: Flag `--version` / `-V` + versi di `--help` dan output `alter id` | ✅ In scope | Sumber tunggal `env!("CARGO_PKG_VERSION")`. |
| VER-2: Versi di TUI (splash + onboarding) | ✅ In scope | Angka polos tanpa wordmark — konsisten penyamaran v0.6.0. |
| PS-1: Presence pasif RAM-only (indikator sesi aktif + "terakhir sesi" per kontak) | ✅ In scope | Tanpa kanal jaringan baru. Hilang saat app ditutup. |
| PS-2: Probe manual on-demand per kontak | ⏸ Conditional | Ditunda ke milestone terpisah — dua open question keras (OQ-2, OQ-3) wajib beres dulu. |
| Status "sedang di room dengan orang lain" | ❌ Out of scope — **ditolak permanen** | Membocorkan pola komunikasi (siapa-bicara-dengan-siapa/kapan). Lihat Bagian 6. |
| Presence polling otomatis / broadcast ke kontak | ❌ Out of scope | Menciptakan pola traffic periodik yang membantu korelasi — wilayah R-05, defer ke evaluasi Gosling v2. |
| Persist last-seen ke disk | ❌ Out of scope | Metadata sosial baru di disk = mundur secara anti-forensik. |
| Skip/pangkas handshake Noise_IK, ubah HANDSHAKE_TIMEOUT / TOR_*_TIMEOUT / ACCEPT_IDLE_TIMEOUT | ❌ Out of scope | Locked — lihat CX-D01. |

---

## 3. Verifikasi Kode (17 Juli 2026)

Semua klaim di bawah ditelusuri ulang ke kode aktual pada commit `a1f4c11` — bukan disalin dari catatan lama. Baris dirujuk apa adanya per tanggal dokumen.

### 3.1 Anatomi delay koneksi (Masalah CX)

| Tahap | Lokasi | Durasi tipikal | Terlihat di UI? |
|---|---|---|---|
| Bootstrap Tor client (sekali per proses, background) | `src/main.rs:426-440`, `src/transport/tor.rs:83-99` | 30–60 dtk | ✅ Badge `LINKING Ns` (v0.5.7) |
| Launch onion service + retry lock file | `src/transport/tor.rs:152-218` | detik | ⚠️ Digabung dalam `LINKING` |
| **Publikasi descriptor onion** setelah launch | komentar `src/transport/mod.rs:130-131` | **1–2 menit (first-connect)** | ❌ **Badge sudah `◉ ONLINE`** (`src/tui/ui/main.rs:172-173` via `app.tor` terisi di `src/tui/mod.rs:172-173`) |
| Race LAN ∥ Tor di `establish()` | `src/transport/mod.rs:160-230` | — (paralel, bukan sekuensial; `LAN_AUTO_TIMEOUT` 3 dtk hanya batas percobaan LAN di dalam race) | ❌ Satu spinner + nama peer (`src/tui/ui/main.rs:198-204`), tanpa fase/elapsed |
| Dial Tor dengan retry | `tor_dial_with_retry`, `src/transport/mod.rs:267-287`: backoff 2s ×2 s/d cap 30s, deadline total 300s (`mod.rs:132`) | 0 dtk (descriptor siap) — puluhan dtk (menunggu descriptor) | ❌ Tidak ada "percobaan ke-N" |
| Responder menunggu accept | `accept_timeout(TOR_ACCEPT_TIMEOUT=300s)`, `mod.rs:133,183-187` | pasif | ❌ Tak dibedakan dari dialing |
| Handshake Noise_IK 2 pesan | `src/session/mod.rs:122-178`, timeout 120s hanya upper bound anti-slowloris | < 1 RTT Tor (detik) | ✅ `Handshaking` |

**Kesimpulan analisis (a):** delay yang dikeluhkan **didominasi oleh publikasi descriptor pada first-connect + penalti backoff retry**, diperparah dua gap transparansi: (1) badge `ONLINE` prematur membuat user berekspektasi koneksi instan; (2) fase `Connecting` buta total — tidak ada elapsed, tidak ada jalur, tidak ada hitungan percobaan. Setelah descriptor ter-publish (koneksi kedua dst. dalam proses yang sama), koneksi memang cepat. Handshake Noise_IK bukan sumber delay yang berarti.

**Perbaikan nyata yang tersedia (b):** transparansi granular (dampak persepsi terbesar), badge jujur berbasis status service dari arti (menghilangkan percobaan prematur), dan merapatkan cap backoff (memangkas penalti deteksi-kesiapan hingga ~15 dtk worst-case tanpa menambah beban jaringan berarti). Caching descriptor bukan opsi aplikasi — descriptor dikelola HsDir/arti, bukan ALTER; kunci onion service *sudah* persisten di state dir sehingga alamat stabil antar-run.

### 3.2 Versi (Masalah VER)

- `grep CARGO_PKG_VERSION src/` → nihil. `grep -i version src/` hanya menemukan versi *vault* dan *protokol capability* — tidak ada versi rilis.
- Parser CLI manual di `src/main.rs:74-110` tidak mengenal `--version`/`-V`; `help_text()` (`main.rs:150-185`) tidak mencantumkan versi.
- Tidak ada layar/footer TUI yang menampilkan versi.

### 3.3 Presence (Masalah PS)

- Satu-satunya state adalah `RoomState` (`src/tui/types.rs:79-86`) — status sesi lokal dengan SATU peer, bukan presence per kontak. Daftar kontak polos tanpa indikator.
- **Temuan penting:** accept loop onion service (`handle_rend_requests`, `src/transport/tor.rs:195-210`) berjalan terus dan **auto-accept** setiap rendezvous dari kontak authorized, terlepas user sedang idle atau di room. Artinya: **kontak yang sudah tertaut invite secara teknis SUDAH bisa mendeteksi kita online hari ini** (connect Tor-level sukses = aplikasi jalan). Menampilkan status online/offline *ke kontak* bukan kebocoran baru — yang menciptakan kebocoran baru adalah **mengotomatiskan polling** (pola traffic periodik) dan **memperkaya granularitas** ("sedang di room dengan siapa").
- **Risiko teknis probe:** stream masuk mengantri di channel bounded `INCOMING_QUEUE_CAP = 8` (`tor.rs:53`) dan baru dikonsumsi saat responder masuk `establish()`. Stream probe yang sudah mati akan "meracuni" antrian: `establish()` menyerahkannya ke handshake → EOF → sesi gagal. Jalur Tor **tidak punya** padanan `accept_live` (mitigasi NET-6 hanya ada di jalur TCP LAN, `src/transport/mod.rs:38-59`). Ini prasyarat keras sebelum fitur probe apa pun (OQ-3).

---

## 4. Keputusan Desain (Locked)

Semua keputusan di bawah diputuskan dalam sesi desain 17 Juli 2026. Tidak perlu dipertanyakan ulang saat implementasi.

### 4.1 CX — Transparansi & Percepatan Koneksi

| ID | Keputusan | Rasional |
|---|---|---|
| CX-D01 | **Jaminan keamanan tidak disentuh:** Noise_IK 2-message tetap; `HANDSHAKE_TIMEOUT` 120s, `TOR_DIAL_TOTAL_TIMEOUT`/`TOR_ACCEPT_TIMEOUT` 300s, `ACCEPT_IDLE_TIMEOUT` 10s, `LAN_AUTO_TIMEOUT` 3s **tidak berubah**. | Timeout ini adalah mitigasi terdokumentasi (DoS-3 slowloris, NET-6 silent-hold) plus ruang koordinasi dua user. "Cepat" tidak boleh dibeli dengan regresi keamanan. |
| CX-D02 | **Kanal progress baru dari `establish()`:** parameter `Option<UnboundedSender<EstablishPhase>>`, emisi **fire-and-forget** (`let _ = tx.send(..)`, tanpa `.await`). Enum milik modul `transport` (bukan `session`) demi layering. | UI butuh fase nyata, transport tidak boleh bergantung ke tipe session/TUI. Non-blocking menjamin timing race LAN∥Tor tidak berubah sedikit pun. |
| CX-D03 | **Badge Tor tiga-fase:** `LINKING` (bootstrap+launch) → `PUBLISHING` (service jalan, descriptor belum confirmed) → `ONLINE` (descriptor ter-publish), **hanya bila** arti-client 0.43 mengekspos status ini (OQ-1). Bila tidak: badge tetap dua-fase seperti sekarang + hint teks jujur "peer baru bisa menemukanmu ±1–2 menit setelah ONLINE" di popup invite. | Jangan pernah menampilkan status yang tidak bisa dibuktikan dari API. Heuristik timer palsu ("anggap published setelah 90 dtk") ditolak — itu bohong dengan langkah ekstra. |
| CX-D04 | **Cap backoff dial Tor: `MAX_DELAY` 30s → 15s.** Urutan menjadi 2, 4, 8, 15, 15, … Deadline total 300s tetap. | Memangkas worst-case "descriptor sudah siap tapi dialer sedang tidur" dari 30 dtk ke 15 dtk. Menambah ~4–5 percobaan dial per jendela 5 menit — beban HsDir/rendezvous marginal. Bukan timeout keamanan (bukan jendela handshake/accept); murni pacing retry. Boleh di-rollback satu konstanta bila telemetri manual menunjukkan masalah. |
| CX-D05 | Status room `Connecting` menampilkan **fase + elapsed**: `◌ mencari via LAN…`, `◌ menghubungi via Tor (percobaan 3 · 47 dtk)…`, `◌ menunggu peer terhubung… (47 dtk)`, mengikuti pola elapsed `LINKING Ns` dari v0.5.7. | Presedennya sudah terbukti: v0.5.7 menyelesaikan keluhan "LINKING macet" murni dengan transparansi. Masalah yang sama, obat yang sama. |
| CX-D06 | Fase yang dilaporkan adalah **fakta lokal** (apa yang sedang dilakukan proses ini), bukan klaim tentang peer ("peer offline") yang tidak bisa dibuktikan. | Gagal dial bisa berarti descriptor belum publish, peer belum buka room, ATAU jaringan — jangan menuduh spesifik. |

### 4.2 VER — Versioning

| ID | Keputusan | Rasional |
|---|---|---|
| VER-D01 | **Sumber tunggal:** `pub const VERSION: &str = env!("CARGO_PKG_VERSION");` di `src/lib.rs`. Semua tampilan versi merujuk konstanta ini. | Drift versi mustahil — nilai dijamin compile-time dari `Cargo.toml`. |
| VER-D02 | **Parser manual dipertahankan** (tanpa clap). `--version` dan `-V` ditangani sebagai match arm baru: cetak `alter {VERSION}` ke stdout, exit 0. | Konsisten keputusan "binary kecil" yang sudah locked; satu match arm, nol dependensi. |
| VER-D03 | **Di TUI: angka polos `v{VERSION}` tanpa wordmark**, redup (DIM), di layar splash dan onboarding saja — bukan footer chat. | v0.6.0 menghapus wordmark "ALTER" dari seluruh layar demi penyamaran. String `v0.7.0` polos tidak mengidentifikasi aplikasi; menaruhnya di layar transien (splash/onboard) menjaga layar kerja utama tetap netral. |
| VER-D04 | Output `alter id` dan `help_text()` menyertakan versi (konteks CLI, bukan TUI — help sudah menyebut nama ALTER). | Titik yang paling sering di-copy-paste ke laporan bug. |
| VER-D05 | **Versi rilis TIDAK dikirim ke peer** — capability JSON (`CAP_JSON`, versi protokol) tidak ditambahi versi build. | Versi build presisi = fingerprinting surface (peer tahu build mana yang punya bug apa). Peer cukup tahu capability, bukan versi. |

### 4.3 PS — Presence Terbatas

| ID | Keputusan | Rasional |
|---|---|---|
| PS-D01 | **Tidak ada kanal presence baru dan tidak ada polling otomatis — permanen untuk v0.x.** Presence hanya *derivat pasif* dari koneksi yang memang terjadi. R-05/Gosling tetap deferred ke v2. | Polling periodik ke onion kontak menciptakan pola traffic teratur yang membantu korelasi + mengumumkan jam aktif kita ke jaringan. Persis metadata yang ALTER sembunyikan. |
| PS-D02 | Presence apa pun hanya visible ke **kontak yang tertaut invite** — sudah ditegakkan di lapisan Tor oleh restricted discovery (SEC-13). Tidak ada mekanisme yang memperluasnya. | Non-kontak tidak bisa resolve descriptor kita sama sekali; jangan buat jalur baru yang mengubah itu. |
| PS-D03 | **"Online sedang-di-room-lain" / "sibuk dengan siapa" DITOLAK permanen.** Granularitas maksimum: sesi-aktif-dengan-SAYA / terakhir-sesi-dengan-SAYA / tidak diketahui. | Status "sibuk" membocorkan pola komunikasi (kapan berbicara, berapa lama, korelasi dua kontak yang sama-sama "sibuk" = kemungkinan sedang bicara satu sama lain). Ini kebocoran metadata paling berbahaya dari usulan awal — dan justru satu-satunya bagian yang pasti dipotong. |
| PS-D04 | **Presence RAM-only, kasar, per-run:** `HashMap<fingerprint, PresenceInfo>` di `App`; hilang saat aplikasi ditutup; ikut dibersihkan panic-wipe; TIDAK pernah disentuh file kontak terenkripsi. Tampilan waktu kasar ("baru saja", "N mnt lalu"), bukan timestamp presisi. | Persist = metadata sosial forensik baru di disk, mundur dari AF-1. Kasar per-run cukup untuk UX ("dia tadi ada") tanpa membangun log aktivitas. |
| PS-D05 | **Probe manual on-demand** (tekan tombol pada kontak → satu percobaan jangkauan → hasil ephemeral) = **conditional, milestone terpisah (M10)**, hanya jalan bila OQ-2 (API arti fetch-descriptor-only) dan OQ-3 (drain stream basi di responder) terjawab aman. Tanpa itu, fitur ini tidak dibangun. **[Update 18 Jul 2026: OQ-2 terjawab NEGATIF → probe DIBATALKAN; digantikan PS-D06/PS-D07 di bawah.]** | Probe termurah yang jujur adalah resolve descriptor tanpa rendezvous (tidak menyentuh peer sama sekali, hanya HsDir). Bila arti memaksa rendezvous penuh, probe menabrak queue-poisoning (Bagian 3.3) dan meninggalkan jejak connect di peer — trade-off harus diputuskan dengan API nyata di tangan, bukan asumsi. |
| PS-D06 | **(M10, 18 Jul 2026) Presence derivat dial-vs-handshake** menggantikan probe: dial Tor yang SUKSES saat user menekan Enter = bukti aplikasi peer berjalan → dicatat sebagai presence `DeviceReachable` ("on N mnt" di daftar kontak) dan, bila handshake lalu sunyi > `HANDSHAKE_TIMEOUT`, UI memberi pesan spesifik "perangkat peer online — dia belum membuka room" (error baru `Error::HandshakeTimeout`, lokal, tidak pernah dikirim ke peer). Nol kanal jaringan baru, nol polling — sinyal lahir dari percobaan connect yang memang dilakukan user. | OQ-2 negatif membuat probe pasti meninggalkan jejak + meracuni antrian peer. Sinyal derivat memberi jawaban yang sama bergunanya ("app-nya nyala") tanpa satu pun trade-off privasi, konsisten penuh dengan PS-D01. |
| PS-D07 | **(M10, 18 Jul 2026) Drain stream basi di jalur accept Tor** — padanan `accept_live` (NET-6) untuk `accept_timeout`: setiap stream dari antrian dicek hidup (baca byte pertama dalam `ACCEPT_IDLE_TIMEOUT` 10s); bangkai (EOF) dan diam (silent) dibuang, loop lanjut sampai `TOR_ACCEPT_TIMEOUT` 300s habis. Byte yang terbaca dikembalikan via `PrefixedStream` agar frame handshake utuh. Kedua konstanta locked TIDAK berubah. | Menutup queue-poisoning (Bagian 3.3): initiator yang menyerah/batal meninggalkan bangkai di antrian (cap 8) yang dulu diserahkan ke handshake dan menggagalkan sesi responder. Bonus: initiator yang MASIH menunggu (jendela 120s) byte msg1-nya sudah ada → responder yang masuk room belakangan langsung tersambung. |

---

## 5. Spesifikasi

### 5.1 CX — Progress koneksi

Enum baru di `src/transport/mod.rs`:

```rust
/// Fase pembentukan koneksi, dilaporkan best-effort ke UI.
/// Fakta lokal — bukan klaim tentang kondisi peer (CX-D06).
#[derive(Clone, Copy, Debug)]
pub enum EstablishPhase {
    /// mDNS browse/advertise aktif (hanya bila LAN enabled).
    LanSearching,
    /// Initiator: percobaan dial Tor ke-N (mulai dari 1).
    TorDialing { attempt: u32 },
    /// Responder: onion service siap, menunggu peer melakukan rendezvous.
    TorWaitingPeer,
}
```

Signature `establish()` bertambah satu parameter: `progress: Option<tokio::sync::mpsc::UnboundedSender<EstablishPhase>>`. Titik emisi:

| Titik | Event |
|---|---|
| Sebelum race dimulai, bila `lan_enabled` | `LanSearching` |
| Awal `tor_fut` role Initiator + setiap iterasi loop `tor_dial_with_retry` | `TorDialing { attempt: n }` |
| Awal `tor_fut` role Responder | `TorWaitingPeer` |

Alur ke UI: task koneksi di `src/tui/chat.rs` membuat channel progress, spawn forwarder kecil yang memetakan `EstablishPhase` → varian baru `SessionEvent::ConnectProgress(..)` — `handle_session_event` menyimpan fase + tick mulai di `App`, renderer status room menampilkan fase + elapsed. Transisi `RoomState` yang ada (Connecting→Handshaking→Open) **tidak berubah**; progress hanya memperkaya teks saat `Connecting`.

Badge Tor tiga-fase (CX-D03): bila OQ-1 positif, `TorContext` menyimpan handle status stream dari `RunningOnionService`; TUI polling/subscribe dan menahan `◉ ONLINE` sampai state "descriptor uploaded/running" terkonfirmasi, dengan `◇ PUBLISHING` di antaranya. Bila OQ-1 negatif: badge tidak berubah, hint di popup invite (`src/tui/ui/modals.rs:441-444`) ditambah kalimat "Setelah ONLINE, peer baru bisa menemukanmu ±1–2 menit (publikasi descriptor Tor)".

### 5.2 VER — Versioning

```
$ alter --version
alter 0.7.0
$ alter -V
alter 0.7.0
```

- `src/lib.rs`: `pub const VERSION: &str = env!("CARGO_PKG_VERSION");`
- `main.rs` `Args::parse()`: match arm `"--version" | "-V"` → return varian khusus yang dicetak lalu exit 0 (pola sama dengan `--help` yang memakai `Err(help_text())` — implementasi boleh memakai jalur yang sama).
- `help_text()` baris pertama menjadi: `ALTER v{VERSION} — serverless encrypted P2P terminal chat`.
- Output `alter id`: baris `Versi: v{VERSION}` di bawah `Vault:`.
- TUI: `render_splash` (`src/tui/ui/auth.rs`) dan layar Onboard menampilkan `v{VERSION}` kecil redup di bawah ornamen ◆.

### 5.3 PS — Presence pasif Tier 1

Struct baru (RAM-only, `src/tui/app.rs`):

```rust
pub(crate) struct PresenceInfo {
    /// Tick terakhir kali sesi dengan kontak ini terbuka/tertutup (run ini saja).
    pub last_session_tick: u64,
}
// App: pub(crate) presence: HashMap<String /* fingerprint */, PresenceInfo>
```

Sumber update (semuanya event yang sudah ada — nol kanal jaringan baru):

| Event existing | Update |
|---|---|
| `SessionState::Active` diterima (`src/tui/chat.rs:922`) | insert/refresh entry kontak room aktif |
| `PeerLeft` / `Closed` (`chat.rs:945,959`) | refresh `last_session_tick` |
| Panic-wipe | `presence.clear()` |

Render di daftar kontak (`src/tui/ui/main.rs`):

```
● alice          — sesi aktif dengan kita sekarang (RoomState::Open ke kontak ini)
◌ bob · 12 mnt   — pernah sesi dalam run ini, terakhir ±12 menit lalu (dim)
  charlie        — tidak diketahui (tidak pernah sesi dalam run ini)
```

Tidak ada kata "offline" — ALTER *tidak tahu* kontak offline, dan tidak boleh mengaku tahu (konsisten prinsip jangan-overclaim). Label bantuan di footer/onboarding menjelaskan arti tiga status ini.

### 5.4 M10 — Presence derivat dial-vs-handshake + drain stream basi (18 Jul 2026)

**Latar:** setelah OQ-2 terjawab negatif (Bagian 9), probe manual dibatalkan (lihat PS-D06/PS-D07,
Bagian 4.3). M10 diisi ulang dengan fitur yang menjawab kebutuhan yang sama ("apakah kontak sedang
aktif?") tanpa satu pun trade-off privasi — murni membaca hasil percobaan koneksi yang memang user
lakukan saat menekan Enter.

**5.4.1 Drain stream basi (OQ-3, prasyarat teknis).** Padanan `accept_live` (NET-6, jalur LAN) untuk
`TorContext::accept_timeout`:

```rust
// src/transport/mod.rs
async fn first_byte_within<S: AsyncRead + Unpin>(stream: &mut S, idle: Duration) -> Option<u8>;
async fn tor_accept_live(tor: &Arc<TorContext>, total: Duration) -> Option<Conn>;
```

Setiap stream dari antrian (`INCOMING_QUEUE_CAP = 8`) dicek hidup — baca 1 byte dalam jendela
`ACCEPT_IDLE_TIMEOUT` (10s, TIDAK berubah). Bangkai (EOF) dan diam (silent) dibuang, loop mengambil
stream berikutnya sampai `TOR_ACCEPT_TIMEOUT` (300s, TIDAK berubah) habis. Byte yang terlanjur
terbaca dikembalikan ke pembaca lewat wrapper `PrefixedStream<S>` (implementasi `AsyncRead`/
`AsyncWrite` manual) sehingga frame handshake Noise msg1 tetap utuh byte-per-byte.

Efek samping yang diinginkan: initiator yang **masih menunggu** dalam jendela handshake 120 detiknya
sudah mengirim byte pertama msg1 begitu koneksi terbentuk — begitu responder mengambil stream itu
dari antrian, ia langsung lolos liveness-check dan handshake selesai. Skenario "peer masuk room
duluan, kita menyusul beberapa puluh detik kemudian" yang sebelumnya berisiko menabrak stream basi
kini tersambung.

**5.4.2 Presence derivat (PS-D06).** `Conn::is_tor()` menandai koneksi Tor; task koneksi di
`src/tui/chat.rs` mengirim `SessionEvent::TransportConnected { tor_initiator }` SEBELUM
`run_session` dipanggil. Bila `tor_initiator` true (kita dial via Tor dan sukses), itu bukti onion
service peer reachable — dicatat sebagai `PresenceInfo { kind: PresenceKind::DeviceReachable, .. }`,
ditampilkan `· on N mnt` di daftar kontak (dibedakan dari `PresenceKind::Session` yang tanpa prefix
"on").

**5.4.3 Handshake sunyi (PS-D06 lanjutan).** `Error::HandshakeTimeout` (baru, lokal — tidak pernah
dikirim ke peer) dipetakan dari timeout pembacaan frame handshake pertama, menggantikan
`ConnectionClosed` generik di kedua cabang (`Role::Initiator`/`Role::Responder`,
`src/session/mod.rs`). Task koneksi menangkap error ini secara eksplisit dan mengirim
`SessionEvent::HandshakeNotAnswered` alih-alih `SessionEvent::Error` generik. UI (`chat.rs`)
membedakan pesan berdasarkan `app.hs_tor_initiator`:

- **Tor initiator + timeout** → "Perangkat {peer} online, tapi dia tidak membuka room dalam 2
  menit." (warn, bukan error — ini kondisi normal, bukan kegagalan)
- **Lainnya** (LAN, atau responder) → "Handshake tidak dijawab peer." (pesan lama, tanpa konteks
  tambahan — tidak ada dasar untuk klaim device-reachable di jalur ini)

Status `RoomState::Handshaking` di UI (`src/tui/ui/main.rs`, header status + area chat) menampilkan
pesan "menunggu dia membuka room" setelah 10 detik sunyi bila `hs_tor_initiator` true, alih-alih
spinner "handshake…" statis sampai timeout 120 detik penuh.

---

## 6. Trade-off Privasi Presence — Evaluasi Eksplisit

Pertanyaan yang wajib dijawab sebelum desain (per instruksi scope):

**Siapa berhak melihat presence siapa?** Hanya kontak yang tertaut invite dua-arah. Ini *sudah* batas teknis hari ini: restricted discovery membuat non-kontak bahkan tidak bisa resolve descriptor (SEC-13). v0.7 tidak menambah visibilitas apa pun untuk pihak mana pun — Tier 1 murni menampilkan informasi yang lahir dari sesi yang user jalankan sendiri.

**Lewat kanal apa?** Tidak ada kanal baru. Tabel opsi yang dievaluasi:

| Opsi | Kanal | Kebocoran | Putusan |
|---|---|---|---|
| A. Broadcast/polling presence otomatis ke semua kontak | Koneksi periodik ke tiap onion kontak | Pola traffic teratur (jam aktif kita diumumkan ke HsDir + guard relay); korelasi antar-kontak; baterai/bandwidth | ❌ Ditolak (PS-D01) — persis wilayah R-05 |
| B. Status "sedang di room lain" (usulan awal user) | Butuh peer menjawab query saat sibuk, atau broadcast state | **Pola komunikasi**: kapan/berapa lama berbicara; dua kontak yang serentak "sibuk" ≈ sedang bicara satu sama lain | ❌ Ditolak permanen (PS-D03) — granularitas paling berbahaya |
| C. Presence pasif dari sesi nyata (Tier 1) | Tidak ada — data lahir dari koneksi yang memang terjadi | Nol tambahan di jaringan; RAM-only di lokal | ✅ **Dipilih untuk v0.7** |
| D. Probe manual on-demand per kontak | Satu resolve descriptor (ideal) atau satu rendezvous (fallback) saat user menekan tombol | Satu jejak lookup per aksi sadar user; bila rendezvous: peer bisa mendeteksi probe + risiko queue-poisoning | ❌ **Dibatalkan (18 Jul 2026)** — OQ-2 negatif; digantikan opsi E |
| E. Presence derivat dial-vs-handshake (M10 aktual) | Tidak ada — dibaca dari hasil percobaan `establish()`/handshake yang memang user jalankan | Nol tambahan di jaringan; RAM-only; tidak ada aksi baru yang bisa dideteksi peer (dial yang sama persis terjadi baik fitur ini ada atau tidak) | ✅ **Dipilih (M10, 18 Jul 2026)** |

**Mengapa "batasi granularitas" adalah pilihan yang benar di sini:** fakta di Bagian 3.3 menunjukkan online-visibility ke kontak authorized sudah inheren ada di arsitektur saat ini (accept loop auto-accept). Tier 1 tidak memperluasnya. Sebaliknya, dua fitur yang ditolak (A dan B) masing-masing *menciptakan* kebocoran baru: pola traffic dan pola komunikasi. Keduanya baru layak dibuka kembali bersama evaluasi Gosling penuh di v2 — bukan lewat jalan pintas di v0.x.

**Konsekuensi dokumen:** THREAT-MODEL.md Bagian 3 (butir presence) wajib diperbarui bersama implementasi M9: menyatakan eksplisit (1) kontak authorized dapat mendeteksi kita online (inheren, bukan regresi baru), (2) indikator presence TUI bersifat pasif/RAM-only, (3) R-05 tetap terbuka.

---

## 7. Arsitektur Implementasi

| File | Perubahan | Masalah |
|---|---|---|
| `src/lib.rs` | Konstanta `VERSION`. | VER |
| `src/main.rs` | Match arm `--version`/`-V`; versi di `help_text()` dan output `alter id`. | VER |
| `src/tui/ui/auth.rs` | `v{VERSION}` redup di splash; idem layar onboarding (file renderer onboard mengikuti lokasi aktual `Screen::Onboard`). | VER |
| `src/transport/mod.rs` | Enum `EstablishPhase`; param `progress` di `establish()`/`tor_dial_with_retry`; `MAX_DELAY` 30s→15s. M10: `PrefixedStream<S>`, `Conn::is_tor()`, `first_byte_within()`, `tor_accept_live()`; kedua jalur responder Tor di `establish()` dialihkan ke `tor_accept_live`. | CX, M10 |
| `src/transport/tor.rs` | (Kondisional OQ-1) expose status stream `RunningOnionService`. | CX |
| `src/error.rs` | M10: varian `Error::HandshakeTimeout` (lokal, tidak dikirim ke peer). | M10 |
| `src/session/mod.rs` | Varian `SessionEvent::ConnectProgress(EstablishPhase)` (event-only; state machine sesi tidak berubah). M10: varian `TransportConnected { tor_initiator }`, `HandshakeNotAnswered` (event-only); timeout baca frame handshake pertama (kedua cabang role) dipetakan ke `Error::HandshakeTimeout`. | CX, M10 |
| `src/tui/chat.rs` | Channel progress + forwarder di task koneksi; handler event progress; update `presence` dari event sesi. M10: kirim `TransportConnected` sebelum `run_session`; tangkap `Error::HandshakeTimeout` dari hasil `run_session` (sebelumnya dibuang) → `HandshakeNotAnswered`; `touch_presence_device()`; reset state M10 di `leave_room`/error paths. | CX, PS, M10 |
| `src/tui/types.rs` | M10: enum `PresenceKind { Session, DeviceReachable }`; `PresenceInfo` field `kind` + rename `last_session_tick`→`last_tick`. | M10 |
| `src/tui/app.rs` | Field `connect_phase`/`connect_started_tick`; `presence: HashMap<..>`; clear di panic-wipe. M10: field `hs_tor_initiator`, `handshake_started_tick`; `touch_presence_device()`; `handshake_elapsed_secs()`; `presence_label` cabang per `PresenceKind`. | CX, PS, M10 |
| `src/tui/ui/main.rs` | Render fase+elapsed saat `Connecting`; badge `PUBLISHING` (kondisional); indikator presence di daftar kontak. M10: status `Handshaking` menampilkan "menunggu dia membuka room" setelah 10 dtk sunyi bila `hs_tor_initiator`. | CX, PS, M10 |
| `src/tui/ui/modals.rs` | Hint publikasi descriptor di popup invite (jalur fallback OQ-1 negatif). | CX |
| `THREAT-MODEL.md` | Perbarui butir presence (lihat Bagian 6); M10 menambah kategori presence baru (`DeviceReachable`) yang perlu disebut eksplisit. | PS, M10 |
| `README.md` | Dokumentasi `--version`, indikator presence, changelog. | Semua |

Dependensi baru: **tidak ada**.

---

## 8. Acceptance Criteria

> **Status implementasi 17 Jul 2026:** M7/M8/M9 terimplementasi penuh (lihat catatan per item).
> Dua item menunggu uji manual dua mesin di jaringan Tor nyata (skenario ROADMAP-v0.7.md M8).

### VER
- [x] **VER-AC-01** — `alter --version` dan `alter -V` mencetak `alter {versi Cargo.toml}` lalu exit 0, tanpa menyentuh vault/Tor/jaringan.
      Match arm di `Args::parse()` sebelum jalur vault/Tor; diverifikasi jalan langsung pada binary.
- [x] **VER-AC-02** — `alter --help` dan output `alter id` memuat versi yang sama.
      `help_text()` via `format!`; `alter id` baris `Versi:` di bawah `Vault:`.
- [x] **VER-AC-03** — Splash dan onboarding menampilkan `v{versi}`; string "ALTER" TIDAK ditambahkan kembali ke layar TUI mana pun (regresi penyamaran v0.6.0).
      Yang dirender hanya `v{N}` polos (splash: baris DIM di bawah subtitle; onboard: footer).
- [x] **VER-AC-04** — Nol literal versi hardcoded: grep `0\.7\.0` di `src/` nihil (semua via `VERSION`).
- [x] **VER-AC-05** — Frame protokol ke peer (capability dll.) tidak memuat versi rilis.
      `CAP_JSON` tidak disentuh.

### CX
- [ ] **CX-AC-01** — Selama `RoomState::Connecting`, status menampilkan fase (LAN mencari / Tor dial percobaan-N / menunggu peer) + elapsed detik berjalan.
      *Implementasi selesai* (header + area chat + hint >20 dtk); centang final menunggu uji manual dua mesin.
- [x] **CX-AC-02** — Emisi progress non-blocking: dengan receiver progress di-drop, `establish()` tetap berfungsi identik.
      Test `establish_succeeds_with_dropped_progress_receiver`.
- [x] **CX-AC-03** — Semua konstanta locked CX-D01 tidak berubah nilainya (diverifikasi review diff: `HANDSHAKE_TIMEOUT` 120s, `TOR_DIAL_TOTAL_TIMEOUT`/`TOR_ACCEPT_TIMEOUT` 300s, `ACCEPT_IDLE_TIMEOUT` 10s, `LAN_AUTO_TIMEOUT` 3s utuh; satu-satunya yang berubah adalah cap backoff sesuai CX-D04).
- [x] **CX-AC-04** — `tor_dial_with_retry`: cap backoff 15s, deadline total tetap 300s; urutan delay tercakup unit test.
      Test `tor_dial_backoff_sequence_caps_at_15s` (2, 4, 8, 15, 15).
- [ ] **CX-AC-05** — Badge: `◉ ONLINE` hanya setelah konfirmasi descriptor published, `PUBLISHING` di antaranya.
      OQ-1 terjawab POSITIF — jalur utama terpasang (`status_events()` → `service_reachable()`); hint
      PUBLISHING juga ditambahkan di popup invite. Centang final menunggu uji manual di jaringan Tor
      nyata (cold start: LINKING → PUBLISHING → ONLINE).
- [x] **CX-AC-06** — Test integrasi sesi existing (roundtrip LAN, reject unknown peer, file transfer e2e) tetap hijau tanpa modifikasi asersi. Seluruh suite lulus.

### PS
- [x] **PS-AC-01** — Kontak dengan sesi aktif ditandai `●`; kontak yang pernah sesi dalam run ini menampilkan label waktu kasar; sisanya polos (tanpa klaim "offline").
      Render di `render_contacts`; update presence HANYA pasca-handshake (Active/PeerLeft/Closed/leave —
      identitas terbukti kriptografis, dial gagal tidak menyentuh presence).
- [x] **PS-AC-02** — Tidak ada koneksi jaringan baru yang dibuat oleh fitur presence: nol dial/lookup tambahan (diverifikasi review — modul presence tidak menyentuh `src/transport/`).
- [x] **PS-AC-03** — Data presence tidak pernah ditulis ke disk (format file kontak tidak berubah), dan `presence.clear()` masuk jalur panic-wipe.
- [x] **PS-AC-04** — Restart aplikasi → semua indikator presence kembali kosong (state hidup hanya di `App`, tidak diserialisasi).
- [x] **PS-AC-05** — THREAT-MODEL.md diperbarui sesuai Bagian 6 (butir presence Bagian 3 dirinci: visibilitas inheren ke kontak authorized + sifat pasif indikator v0.7).

### M10 (18 Jul 2026)
- [x] **M10-AC-01** — Drain stream basi: stream bangkai (EOF) dan diam (silent) di antrian Tor dibuang, tidak pernah diserahkan ke handshake.
      Test `first_byte_within_distinguishes_dead_silent_and_live_streams`.
- [x] **M10-AC-02** — Byte pertama yang terbaca saat liveness-check tidak hilang — frame handshake tetap utuh.
      Test `prefixed_stream_returns_liveness_byte_first_then_rest`.
- [x] **M10-AC-03** — Konstanta locked `ACCEPT_IDLE_TIMEOUT` (10s) dan `TOR_ACCEPT_TIMEOUT` (300s) tidak berubah nilainya (diverifikasi review diff — `tor_accept_live` memakai keduanya sebagai parameter, tidak mendefinisikan nilai baru).
- [x] **M10-AC-04** — Dial Tor sukses sebagai initiator → presence `DeviceReachable` tercatat SEBELUM hasil handshake diketahui (tidak menunggu Active).
      `SessionEvent::TransportConnected` dikirim sebelum `run_session` dipanggil.
- [x] **M10-AC-05** — Handshake sunyi setelah dial Tor sukses → pesan UI spesifik ("perangkat online, belum buka room"), bukan error generik "Koneksi gagal: connection closed".
      `Error::HandshakeTimeout` dibedakan dari `Error::ConnectionClosed` di seluruh jalur (session, chat.rs).
- [x] **M10-AC-06** — Handshake sunyi di jalur LAN/responder (tanpa bukti device-reachable) tetap pesan generik lama — tidak ada klaim presence yang tidak berdasar.
      Dicabangkan via `app.hs_tor_initiator`.
- [x] **M10-AC-07** — Nol kanal jaringan baru: `tor_accept_live`/`first_byte_within` hanya membaca stream yang SUDAH ada di antrian; tidak ada `connect()`/dial tambahan yang dipicu oleh M10 (diverifikasi review — kedua fungsi tidak memanggil `TorClient::connect` atau `TorContext::connect`).
- [x] **M10-AC-08** — Test integrasi sesi existing tetap hijau tanpa modifikasi asersi. Suite penuh: 121/121 lulus (naik dari 119 — 2 test baru M10).
- [ ] **M10-AC-09** — Verifikasi manual dua mesin: skenario "A dial ke B yang app-nya jalan tapi belum buka room" menghasilkan pesan "online, belum buka room" dalam ≤15 detik sunyi (bukan menunggu 120s), dan begitu B menekan Enter, sesi A yang masih menunggu langsung tersambung (bukti efek samping 5.4.1 bekerja).
      Menunggu sesi uji manual bersama CX-AC-01/05 (ROADMAP-v0.7.md M8).

---

## 9. Open Questions

| ID | Pertanyaan | Menahan apa | Cara menjawab |
|---|---|---|---|
| OQ-1 | ~~Apakah arti-client/tor-hsservice 0.43 mengekspos status onion service yang membedakan "running" vs "descriptor uploaded"?~~ **TERJAWAB POSITIF (17 Jul 2026):** `RunningOnionService::status_events()` ada di tor-hsservice 0.43 (`src/lib.rs:513`), mengembalikan stream `OnionServiceStatus` dengan `State { Shutdown, Bootstrapping, DegradedReachable, DegradedUnreachable, Running, Recovering, Broken }` dan helper `State::is_fully_reachable()` (= `Running \| DegradedReachable`). Jalur utama badge `PUBLISHING` diimplementasikan di `src/transport/tor.rs` (`service_reachable()`). | ~~CX-D03 jalur utama~~ — selesai. | Diverifikasi terhadap source crate di registry cargo lokal. |
| OQ-2 | ~~Apakah arti mengekspos "resolve descriptor onion tanpa rendezvous" sebagai API publik?~~ **TERJAWAB NEGATIF (18 Jul 2026):** grep `pub fn`/`pub async fn` menyeluruh di `arti-client-0.43.0/src/client.rs` dan `tor-hsclient` — satu-satunya jalur publik untuk menjangkau onion service adalah `TorClient::connect()`/`connect_with_prefs()`, yang melakukan fetch descriptor DAN rendezvous sebagai satu operasi tak terpisah. Tidak ada `resolve`/`describe`/`fetch_descriptor` yang berdiri sendiri. | ~~Seluruh fitur probe manual (PS-D05 / M10)~~ — probe dibatalkan, digantikan PS-D06 (presence derivat, tidak butuh API ini). | Grep API publik terhadap source crate di registry cargo lokal. |
| OQ-3 | ~~Desain drain/validasi stream Tor basi di responder~~ **TERJAWAB (18 Jul 2026):** liveness-check first-byte dengan jendela `ACCEPT_IDLE_TIMEOUT`, dibungkus `PrefixedStream` agar byte tidak hilang — lihat `tor_accept_live()`/`first_byte_within()` di `src/transport/mod.rs` dan spesifikasi Bagian 5.4.1. Semantik `run_session` TIDAK berubah (menerima `Conn` yang sudah tervalidasi hidup, sama seperti sebelumnya). | ~~Prasyarat M10~~ — selesai, terpasang di kode. | Implementasi + 2 unit test (`first_byte_within_distinguishes_dead_silent_and_live_streams`, `prefixed_stream_returns_liveness_byte_first_then_rest`). |

---

## 10. Changelog

**v0.7 (draft)** — 17 Juli 2026: Initial draft. Tiga scope: transparansi & percepatan koneksi (CX), versioning (VER), presence pasif terbatas (PS). Verifikasi kode penuh terhadap commit `a1f4c11`; keputusan penolakan permanen presence granular "sedang-di-room-lain" (PS-D03) dan larangan polling otomatis (PS-D01) dikunci dengan rasional privasi eksplisit di Bagian 6.
**v0.7.0** — 17 Juli 2026: Implementasi M7/M8/M9 selesai. OQ-1 terjawab positif (badge `PUBLISHING` jalur utama terpasang via `status_events()`); acceptance criteria diperbarui dengan catatan verifikasi — CX-AC-01/05 menunggu uji manual dua mesin, sisanya tercentang. `Cargo.toml` → 0.7.0; THREAT-MODEL.md & README diperbarui. *(Entri ini sebelumnya salah dilabeli "v0.7.1" — diperbaiki 18 Jul 2026 agar cocok dengan `Cargo.toml` yang sesungguhnya dibump saat itu.)*
**v0.7.1** — 18 Juli 2026: **M10 diisi ulang** setelah diskusi lanjutan soal "tanda kontak sedang aktif". OQ-2 diriset dan terjawab negatif (arti-client 0.43 tidak punya API resolve-descriptor-tanpa-rendezvous) → probe manual (PS-D05) **dibatalkan**, bukan ditunda. Digantikan PS-D06 (presence derivat dial-vs-handshake: dial Tor sukses = bukti app peer jalan, dicatat sebagai `PresenceKind::DeviceReachable`; handshake yang lalu sunyi memberi pesan spesifik lewat `Error::HandshakeTimeout` baru) dan PS-D07 (drain stream basi di accept loop Tor — `tor_accept_live`/`PrefixedStream`, menjawab OQ-3 sekaligus menutup risiko queue-poisoning yang didokumentasikan di Bagian 3.3). Nol kanal jaringan baru, nol polling — seluruh sinyal lahir dari percobaan `establish()` yang memang dilakukan user. `Cargo.toml` → 0.7.1; suite test 121/121 (2 test baru). M10-AC-09 (verifikasi manual dua mesin) menyusul CX-AC-01/05 yang sudah pending sejak v0.7.0.
