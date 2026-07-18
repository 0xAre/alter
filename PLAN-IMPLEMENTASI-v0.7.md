# Plan Implementasi v0.7 — CX / VER / PS

> **Base:** [PRD-alter-v0.7.md](PRD-alter-v0.7.md) (semua ID keputusan CX-D/VER-D/PS-D dirujuk dari sana)
> **Tanggal:** 17 Juli 2026 · **Baseline kode:** commit `a1f4c11`, v0.6.1
> Dokumen ini adalah rencana eksekusi: file yang disentuh, urutan (dependensi antar-perubahan),
> dan risiko regresi per masalah. Untuk fase rilis & kriteria selesai per milestone, lihat
> [ROADMAP-v0.7.md](ROADMAP-v0.7.md).
>
> **STATUS: DIEKSEKUSI PENUH — 17 Juli 2026 (hari yang sama).** Ketiga unit (CX → VER → PS,
> urutan aktual CX duluan karena paling krusial) selesai; clippy `-D warnings` + seluruh test
> hijau; OQ-1 terjawab positif sehingga langkah CX #7 memakai jalur utama (badge `PUBLISHING`
> via `status_events()`) DAN hint popup invite sekaligus. Sisa kerja: uji manual dua mesin
> (ROADMAP M8) dan commit/tag oleh maintainer. Catatan penyimpangan kecil dari rencana:
> presence di-key `[u8; 32]` ed25519_pub (bukan fingerprint string — hemat hashing per frame),
> dan versi di layar Onboard ditaruh di footer (bukan badan kartu) agar tinggi kartu tak berubah.
>
> **UPDATE M10 — 18 Juli 2026.** M10 (semula "probe manual", ditahan di gerbang OQ-2/OQ-3) diisi
> ulang total: OQ-2 terjawab negatif (riset API `arti-client`, lihat PRD Bagian 9) sehingga probe
> dibatalkan permanen, digantikan **presence derivat dial-vs-handshake** (`PresenceKind::
> DeviceReachable`, `Error::HandshakeTimeout`) dan **drain stream basi** (`tor_accept_live`,
> `PrefixedStream`, menjawab OQ-3). Rencana eksekusi unit ini tidak pernah ditulis terpisah
> (langsung dikerjakan sebagai perpanjangan dokumen ini) — lihat PRD Bagian 5.4 untuk spesifikasi
> dan ROADMAP-v0.7.md bagian M10 untuk kriteria selesai. `Cargo.toml` → v0.7.1; test 121/121;
> M10-AC-09 (uji manual dua mesin) digabung ke sesi uji CX-AC-01/05 yang sudah pending.

---

## 0. Prinsip Eksekusi

1. **Tiga masalah = tiga unit kerja independen** — dikerjakan dan di-merge terpisah (VER → CX → PS), supaya regresi mudah dibisect. Tidak ada perubahan yang menumpang unit lain.
2. **Konstanta locked CX-D01 tidak disentuh.** Checklist review setiap PR unit CX wajib memverifikasi diff TIDAK mengubah: `HANDSHAKE_TIMEOUT` (`src/session/mod.rs:46`), `TOR_DIAL_TOTAL_TIMEOUT`/`TOR_ACCEPT_TIMEOUT` (`src/transport/mod.rs:132-133`), `ACCEPT_IDLE_TIMEOUT` (`mod.rs:32`), `LAN_AUTO_TIMEOUT` (`mod.rs:26`), dan seluruh logika handshake Noise_IK. Satu-satunya konstanta yang berubah: `MAX_DELAY` backoff (CX-D04).
3. Setiap unit ditutup dengan `cargo test` + `cargo clippy -D warnings` hijau (standar CI existing) sebelum lanjut unit berikutnya.

---

## 1. Unit VER — Versioning (kerjakan pertama: terkecil, nol risiko)

### 1.1 File yang disentuh

| # | File | Perubahan konkret |
|---|---|---|
| 1 | `src/lib.rs` | `pub const VERSION: &str = env!("CARGO_PKG_VERSION");` |
| 2 | `src/main.rs` | (a) Match arm `"--version" \| "-V"` di `Args::parse()` — pakai jalur yang sama dengan `--help` (return `Err(format!("alter {}", alter::VERSION))`; catatan: jalur ini exit code 2 — bila ingin exit 0 untuk `--version` sesuai konvensi, pisahkan varian `Args` atau early-print+exit sebelum `Err`; pilih exit 0). (b) `help_text()`: baris pertama jadi `ALTER v{} — serverless encrypted P2P terminal chat`. (c) Output `alter id`: baris `Versi:` di bawah `Vault:` (sekitar `main.rs:394`). |
| 3 | `src/tui/ui/auth.rs` | `render_splash`: `v{VERSION}` styled DIM di bawah ornamen ◆. |
| 4 | Renderer layar Onboard (verifikasi lokasi aktual — `Screen::Onboard` dirender dari `src/tui/ui/mod.rs`; kemungkinan `ui/main.rs` atau file onboard sendiri) | `v{VERSION}` kecil di pojok/footer layar onboard. |
| 5 | `README.md` | Tambah `--version` di daftar opsi CLI + changelog. |

### 1.2 Urutan & dependensi

`lib.rs` dulu (semua yang lain merujuknya) → `main.rs` → TUI → README. Total setengah hari termasuk verifikasi manual di Windows Terminal.

### 1.3 Risiko regresi

| Risiko | Mitigasi |
|---|---|
| Wordmark "ALTER" tak sengaja kembali ke layar TUI (melanggar penyamaran v0.6.0) | VER-D03: yang dirender hanya `v0.7.0` polos. Review diff renderer: string literal `ALTER` hanya boleh ada di `help_text()`/output CLI. |
| `--version` tersedot ke parsing argumen lain (mis. ditelan sebagai nilai `--name`) | Match arm ditempatkan setara flag lain di loop `while let` — parser manual memproses argumen berurutan, `--version` sebagai token pertama yang berdiri sendiri aman; tambah test parse ringan bila `Args::parse` bisa diuji (saat ini membaca `std::env::args` langsung — cukup uji manual, JANGAN refactor parser hanya demi test di unit ini). |

---

## 2. Unit CX — Transparansi & Percepatan Koneksi

### 2.1 File yang disentuh (urutan pengerjaan = urutan tabel)

| # | File | Perubahan konkret | Bergantung pada |
|---|---|---|---|
| 1 | `src/transport/mod.rs` | (a) `pub enum EstablishPhase { LanSearching, TorDialing { attempt: u32 }, TorWaitingPeer }`. (b) Param baru `progress: Option<UnboundedSender<EstablishPhase>>` di `establish()`; emisi fire-and-forget di: sebelum race (LanSearching bila `lan_enabled`; TorWaitingPeer bila role Responder), dan di `tor_dial_with_retry` (TorDialing per iterasi — fungsi menerima `Option<&UnboundedSender<..>>`). (c) `MAX_DELAY: 30s → 15s` (CX-D04). | — |
| 2 | `src/session/mod.rs` | Varian `SessionEvent::ConnectProgress(crate::transport::EstablishPhase)`. Hanya deklarasi event — `run_session` TIDAK mengirim/menerima varian ini; pengirimnya task koneksi di TUI. | #1 |
| 3 | `src/tui/chat.rs` (fungsi `enter_room`, ~baris 324-345) | Buat `mpsc::unbounded_channel::<EstablishPhase>()`; spawn forwarder `while let Some(p) = rx.recv() => e_tx.send(SessionEvent::ConnectProgress(p))`; pass `Some(tx)` ke `establish()`. Forwarder mati sendiri saat `establish()` selesai (tx di-drop). | #1, #2 |
| 4 | `src/tui/app.rs` | Field `connect_phase: Option<EstablishPhase>`, `connect_started_tick: Option<u64>`; di-reset saat `RoomState` keluar dari `Connecting` dan saat `leave_room`. | #2 |
| 5 | `src/tui/chat.rs` (`handle_session_event`, ~baris 915-960) | Arm `ConnectProgress(p)` → simpan ke `app.connect_phase`; set `connect_started_tick` saat `StateChanged(Connecting)`. | #4 |
| 6 | `src/tui/ui/main.rs` (~baris 196-212) | Saat `Connecting`: render fase + elapsed (`◌ menghubungi via Tor (percobaan 3 · 47 dtk)…`). Pola elapsed meniru `tor_connecting_elapsed_secs()` (`app.rs:366`). | #4 |
| 7 | `src/transport/tor.rs` + `src/tui/ui/main.rs`/`modals.rs` | **Kondisional OQ-1** (riset dulu, lihat 2.2): expose status stream service → badge `PUBLISHING`. Bila OQ-1 negatif: hanya `src/tui/ui/modals.rs:441-444` — tambah hint descriptor 1–2 menit. | Hasil riset OQ-1 |
| 8 | `README.md` | Changelog + catatan perilaku first-connect. | semua |

### 2.2 Riset OQ-1 (dikerjakan paralel, timebox 0.5 hari)

Baca docs.rs `tor-hsservice`/`arti-client` 0.43: apakah `RunningOnionService` punya `status_events()`/`OnionServiceStatus` yang membedakan "running" vs "descriptor uploaded". Hasil menentukan langkah #7 jalur utama vs fallback. **Jangan implement badge tiga-fase dari asumsi** — kalau API tidak memberi sinyal descriptor-uploaded yang eksplisit, pakai fallback hint (sudah disetujui di CX-D03, bukan kegagalan milestone).

### 2.3 Risiko regresi — INI BAGIAN PALING KRITIS DOKUMEN

| Risiko | Kenapa nyata | Mitigasi |
|---|---|---|
| **Perubahan timing race LAN∥Tor** — menambah `.await` di jalur emisi progress bisa menggeser urutan poll `select!` dan menciptakan jendela state baru | Race di `establish()` (`mod.rs:202-229`) adalah jantung koneksi; v0.6.1 baru saja menstabilkannya | Emisi HANYA `let _ = tx.send(..)` (unbounded, sinkron, non-blocking). Larangan keras: tidak ada `.await` baru, tidak ada channel bounded, tidak ada perubahan struktur `select!`. CX-AC-02 menguji `establish()` dengan receiver di-drop. |
| **`MAX_DELAY` 15s mengubah perilaku menunggu descriptor** — lebih banyak dial gagal berturut-turut ke HsDir | Setiap dial gagal tetap satu operasi jaringan Tor | Deadline total 300s tidak berubah → jumlah percobaan naik dari ~11 ke ~15-16 per jendela 5 menit; masih satu digit per menit. Unit test urutan delay (2,4,8,15,15,…). Rollback = satu konstanta. |
| **Guard deadline retry** (`mod.rs:279`: `now + delay > deadline` → return Err) berinteraksi dengan cap baru | Cap lebih kecil = percobaan terakhir bisa lebih dekat ke deadline | Logika guard tidak diubah; test memastikan fungsi tetap berhenti ≤ deadline. |
| **Varian `SessionEvent` baru merusak match exhaustive** di handler TUI / test | `handle_session_event` dan test-test sesi mem-match `SessionEvent` | Compile error akan menunjuk semuanya (enum tanpa `#[non_exhaustive]`) — selesaikan semua arm, JANGAN tambah catch-all `_ =>` yang menyembunyikan varian masa depan. |
| **Badge `PUBLISHING` salah state** (bila OQ-1 positif) — mis. ONLINE tidak pernah tercapai karena salah baca status stream | Status stream arti belum pernah dipakai di codebase ini | Gate ketat: badge fallback ke perilaku lama bila stream error/tak terbaca (fail-open ke tampilan lama yang sudah dikenal, BUKAN menahan ONLINE selamanya). Uji manual dua mesin, first-connect + reconnect. |
| **Progress event bocor setelah room ditutup** — forwarder masih hidup saat user sudah `leave_room` | `leave_room` men-drop `ev_rx` (`chat.rs:452-454`) | Forwarder mengirim via `e_tx` yang sama dengan session task; `e_tx` di-drop saat task koneksi selesai; `ev_rx=None` membuat event terbuang aman. Pastikan `connect_phase` di-reset di `leave_room`. |
| Test sesi existing gagal karena signature `establish()` berubah | `establish` dipanggil di `chat.rs:326` saja (diverifikasi grep), test transport tidak memanggilnya | Call site tunggal → perubahan compile-time; CX-AC-06 mengunci test existing tetap hijau tanpa ubah asersi. |

**Yang secara eksplisit TIDAK dilakukan di unit ini** (garis merah dari PRD, CX-D01):
- Tidak menyentuh `run_session` selain deklarasi varian event.
- Tidak mengubah satu pun timeout keamanan atau urutan/isi pesan handshake.
- Tidak menambahkan "optimasi" spekulatif (prefetch descriptor saat memilih kontak, dial paralel ganda, dsb.) — apa pun yang menambah traffic Tor di luar aksi eksplisit user butuh keputusan desain baru, bukan tumpangan di unit ini.

---

## 3. Unit PS — Presence Pasif Tier 1

### 3.1 File yang disentuh

| # | File | Perubahan konkret | Bergantung pada |
|---|---|---|---|
| 1 | `src/tui/app.rs` | `struct PresenceInfo { last_session_tick: u64 }`; field `presence: HashMap<String, PresenceInfo>`; helper `presence_label(fp, now_tick) -> Option<String>` (format kasar: `baru saja` / `N mnt`); `presence.clear()` di jalur panic-wipe (ikuti lokasi wipe existing di `tui/mod.rs` ~281). | — |
| 2 | `src/tui/chat.rs` | Update presence di arm `StateChanged(Active)`, `PeerLeft`, `StateChanged(Closed)` — fingerprint kontak room aktif sudah tersedia di konteks `enter_room` (simpan `current_peer_fp: Option<String>` di `App` bila belum ada). | #1 |
| 3 | `src/tui/ui/main.rs` (render daftar kontak) | Prefix `●` (sesi aktif) / `◌ + label waktu` (pernah sesi run ini) / polos. Perhitungan waktu dari `tick_count` (10 tick = 1 dtk, ikuti konvensi `tor_connecting_elapsed_secs`). | #1 |
| 4 | `THREAT-MODEL.md` | Perbarui butir presence Bagian 3 sesuai PRD v0.7 Bagian 6 (PS-AC-05) — dalam PR yang sama. | — |
| 5 | `README.md` | Legenda indikator kontak + changelog. | — |

### 3.2 Urutan & dependensi

App state → update dari event → render → dokumen. Tidak bergantung pada unit CX (event yang dipakai sudah ada sejak v0.5.x), tapi dikerjakan setelahnya agar konflik `chat.rs`/`app.rs` minimal.

### 3.3 Risiko regresi

| Risiko | Mitigasi |
|---|---|
| **Scope creep menjadi fitur jaringan** — godaan "sekalian ping kontak" saat implementasi | PS-D01/PS-D05 locked: PR unit PS tidak boleh menyentuh `src/transport/` sama sekali. PS-AC-02 memverifikasi nol call site transport baru. |
| Presence tertulis ke disk tanpa sengaja (ikut serialisasi kontak) | `PresenceInfo` hidup di `App` (TUI layer), BUKAN di `contacts::Contact` — struktur file kontak terenkripsi tidak berubah byte pun. PS-AC-03. |
| Panic-wipe tidak menyapu presence | Tambahkan ke jalur wipe yang sama dengan buffer chat; review checklist. |
| Indikator menyesatkan ("offline" padahal tidak diketahui) | Tiga status saja, tanpa kata offline (PS-AC-01); label dijelaskan di README/onboarding. |
| Fingerprint peer aktif salah di-update saat sesi gagal handshake | Update presence hanya pada `Active` (bukti kriptografis identitas via Noise_IK), bukan pada `Connecting` — koneksi yang gagal verifikasi tidak pernah menyentuh presence. |

### 3.4 M10 — DIEKSEKUSI 18 Juli 2026 (bukan probe manual — lihat riwayat di PRD Bagian 5.4)

Riset OQ-2 (grep API publik `arti-client`/`tor-hsclient` di source registry lokal) menemukan
satu-satunya jalur publik menjangkau onion service adalah `TorClient::connect()` — fetch descriptor
dan rendezvous adalah satu operasi tak terpisah, tidak ada "cek saja". Probe manual dibatalkan;
digantikan fitur yang membaca sinyal dari koneksi yang sudah terjadi.

**File yang disentuh (urutan pengerjaan):**

| # | File | Perubahan konkret |
|---|---|---|
| 1 | `src/error.rs` | Varian `Error::HandshakeTimeout` (lokal, tidak pernah `Display` ke frame wire). |
| 2 | `src/transport/mod.rs` | `PrefixedStream<S>` (wrapper `AsyncRead`/`AsyncWrite` manual — mengembalikan byte liveness-check ke pembaca); `Conn::Tor` dibungkus jadi `Conn::Tor(PrefixedStream<DataStream>)`; `Conn::is_tor()`; `first_byte_within()`; `tor_accept_live()`; kedua jalur responder Tor di `establish()` (race dan Tor-only) dialihkan dari `tor.accept_timeout()` langsung ke `tor_accept_live()`. |
| 3 | `src/session/mod.rs` | Timeout baca frame handshake pertama (kedua cabang `Role::Initiator`/`Role::Responder`) dipetakan ke `Error::HandshakeTimeout` (dulu `ConnectionClosed`). Varian event `TransportConnected { tor_initiator }`, `HandshakeNotAnswered` (event-only — `run_session` tidak mengirimnya). |
| 4 | `src/tui/types.rs` | Enum `PresenceKind { Session, DeviceReachable }`; `PresenceInfo` dapat field `kind`, `last_session_tick` → `last_tick`. |
| 5 | `src/tui/app.rs` | Field `hs_tor_initiator`, `handshake_started_tick`; `touch_presence_device()`; `handshake_elapsed_secs()`; `presence_label()` bercabang per `kind` (`"on N mnt"` untuk `DeviceReachable`). |
| 6 | `src/tui/chat.rs` | Task koneksi kirim `TransportConnected { tor_initiator }` sebelum memanggil `run_session`; hasil `run_session` TIDAK LAGI dibuang (`let _ =`) — dicocokkan ke `Err(Error::HandshakeTimeout)` → `HandshakeNotAnswered`, error lain → `SessionEvent::Error` seperti sebelumnya. Handler `HandshakeNotAnswered` baru: pesan bercabang via `app.hs_tor_initiator`. Reset field M10 di `enter_room`, arm `Error`, dan `leave_room`. |
| 7 | `src/tui/ui/main.rs` | Status `RoomState::Handshaking` (header + area chat): bila `hs_tor_initiator` dan sunyi >10 dtk, tampilkan "menunggu dia membuka room" alih-alih spinner "handshake…" statis. |

**Risiko regresi khusus M10:**

| Risiko | Mitigasi |
|---|---|
| `PrefixedStream` salah urutan byte → frame handshake Noise korup | Test `prefixed_stream_returns_liveness_byte_first_then_rest` mengunci urutan byte persis. |
| `tor_accept_live` infinite-loop bila antrian terus berisi bangkai | Deadline `total` (=`TOR_ACCEPT_TIMEOUT`, tidak berubah) dihitung dari `Instant` tetap di awal, bukan di-reset per-iterasi; `duration_since` saturasi ke nol, bukan panic. |
| Hasil `run_session` yang tadinya dibuang kini di-match — varian error baru bisa lolos tanpa penanganan | Match exhaustive di `chat.rs` (`Ok`/`Err(HandshakeTimeout)`/`Err(_)`) — compiler menjamin semua jalur `Result` tertangani. |
| Pesan "perangkat online" muncul tanpa bukti (di jalur LAN/responder) | Dicabangkan ketat via `app.hs_tor_initiator`, yang HANYA diset true dari `TransportConnected { tor_initiator: true }` — dial Tor initiator sukses adalah satu-satunya sumber. |
| `INCOMING_QUEUE_CAP=8` masih bisa penuh sebelum `tor_accept_live` sempat drain | Tidak berubah dari sebelumnya (backpressure NET-4 sudah ada di `tor.rs`); M10 tidak mengubah kapasitas atau kebijakan drop di level channel, hanya menambah validasi SETELAH stream diambil dari antrian. |

**Yang secara eksplisit TIDAK dilakukan:** tidak ada tombol "cek kontak" baru di UI; tidak ada
`connect()`/dial tambahan yang dipicu M10 (M10-AC-07); tidak ada perubahan ke `ACCEPT_IDLE_TIMEOUT`/`TOR_ACCEPT_TIMEOUT`/`HANDSHAKE_TIMEOUT`; tidak ada status "sedang di room dengan siapa" (PS-D03 tetap berlaku).

---

## 4. Ringkasan Urutan Keseluruhan

```
VER (0.5 hari) ──► CX inti #1-#6 (1-2 hari) ──► CX #7 (0.5-1 hari, cabang sesuai OQ-1)
                        │
                        └─ riset OQ-1 paralel (timebox 0.5 hari)
PS #1-#5 (1-1.5 hari) — setelah CX di-merge
Riset OQ-2/OQ-3 (kapan saja, tidak memblokir) ──► keputusan go/no-go M10
                        │
                        └─ OQ-2 negatif (18 Jul) → M10 diisi ulang (presence derivat +
                           drain stream), dieksekusi langsung hari yang sama (0.5-1 hari)
```

Definisi selesai per unit: acceptance criteria PRD v0.7 Bagian 8 untuk unit tersebut terpenuhi + CI hijau + verifikasi manual dua mesin untuk unit CX dan M10 (skenario first-connect Tor: badge/status/presence berperilaku jujur dari cold start sampai `Open`, termasuk skenario "A dial ke B yang app-nya jalan tapi belum buka room").
