# PRD: BISIK — Chat Tanpa Server, Untuk Semua Orang

> **Status dokumen:** Draft v1.0
> **Tanggal:** 6 Juli 2026
> **Supersedes:** `PRD-nexus-v1.0.md` (konsep NEXUS build-from-scratch) dan `PRD-nexus-v2.0.md` (konsep fusi ALTER×CARAKA). Keduanya diarsipkan — alasan supersede di §2.
> **Posisi proyek:** BISIK adalah **proyek baru dan brand baru**. CARAKA-APP tetap berjalan sebagai proyek terpisah (offline-first mesh untuk kedaruratan). ALTER tetap berjalan sebagai proyek terpisah (terminal chat untuk power user). BISIK meminjam komponen dan pelajaran dari keduanya — bukan menggantikan keduanya.
> **Metodologi:** semua klaim tentang komponen CARAKA yang diadopsi (§9) sudah diverifikasi langsung ke source code pada 6 Juli 2026, bukan hanya ke dokumentasinya. Klaim library Tor Android divalidasi via web search (sumber di §8.4).

---

## 0. Keputusan Kunci — DISETUJUI (6 Juli 2026)

Keempat keputusan di bawah sudah di-approve user pada 6 Juli 2026 sesuai rekomendasi. Statusnya **LOCKED** — jangan diubah tanpa approval eksplisit baru.

| # | Keputusan | Keputusan final | Status |
|---|---|---|---|
| D-01 | **Crypto stack**: libsignal-android (X3DH + Double Ratchet) vs Noise_IK ala ALTER | **libsignal-android.** Offline delivery via mailbox butuh key agreement asinkron (penerima offline saat pesan pertama dikirim) — ini persis masalah yang X3DH+prekeys dirancang untuk selesaikan. Noise_IK mengasumsikan handshake interaktif. libsignal juga sudah diaudit formal dan di-maintain aktif, sedangkan `snow` (crate Noise ALTER) belum diaudit formal (risiko R-06 yang sudah tercatat di ALTER sendiri) | ✅ LOCKED |
| D-02 | **Tor client MVP**: Orbot API vs bundle Tor binary | **MVP: Orbot API** (SOCKS5, risiko implementasi terendah). **v1.1: bundle** via `guardianproject/tor-android` atau `kmp-tor` agar user tidak perlu install app terpisah | ✅ LOCKED |
| D-03 | **Lisensi**: GPL-3.0 vs MIT/Apache-2.0 | **GPL-3.0** — konsisten dengan ekosistem privacy app (Signal, Briar, Session client) dan mencegah fork proprietary tanpa kontribusi balik. Ditetapkan dari hari pertama (pelajaran dari CARAKA yang sampai sekarang tanpa LICENSE) | ✅ LOCKED |
| D-04 | **Mailbox default**: dioperasikan tim BISIK vs sepenuhnya self-host sejak awal | **Tim BISIK mengoperasikan mailbox default** (onboarding tanpa friction), dengan self-host Docker sebagai opsi sejak v1. Murni self-host = friction fatal untuk pengguna awam | ✅ LOCKED |

---

## 1. Ringkasan Eksekutif

**BISIK** adalah aplikasi chat Android dengan UX selevel WhatsApp/Telegram, dengan satu pembeda fundamental: **tidak ada server**. Tidak ada perusahaan yang tahu kamu chat dengan siapa, kapan, dan seberapa sering. Tidak ada database pusat yang bisa diretas, disita, atau disubpoena.

> *"Bicara tanpa didengar siapa pun."*

**Diferensiator inti:**
- **Tanpa server sentral** — pesan mengalir peer-to-peer melalui Tor onion service; tidak ada backend yang menyimpan sosial graph
- **Tor by default, invisible** — semua traffic lewat Tor; pengguna tidak perlu tahu, tidak perlu setting
- **Tanpa nomor telepon, tanpa email** — identitas berbasis kriptografi murni, kontak via QR/link
- **Offline messaging via Onion Mailbox** — pesan tetap sampai walau penerima sedang offline
- **Open source, GPL** — bisa diaudit siapapun

| App | Server yang tahu kamu | Butuh identitas nyata |
|---|---|---|
| WhatsApp | Meta (siapa, kapan, dengan siapa) | Nomor telepon |
| Telegram | Telegram (cloud chat tidak E2E default) | Nomor telepon |
| Signal | Signal Foundation (metadata minimal, tapi tetap ada) | Nomor telepon |
| Session | Node operators (routing metadata) | Tidak |
| **BISIK** | **Tidak ada** | **Tidak** |

**Kenapa ini bisa dikerjakan cepat:** BISIK tidak dimulai dari nol. Dua proyek internal yang sudah matang menjadi donor:
- **CARAKA-APP** (~14k baris Kotlin, production-grade) — donor komponen Android konkret: setup Room+SQLCipher, manajemen passphrase via Keystore, QR identity, design system Compose, pola foreground service, pola outbox retry (peta lengkap di §9)
- **ALTER** (Rust, v0.5.8, teraudit internal) — donor filosofi, threat model, desain UX onboarding, dan desain file transfer

Estimasi penghematan dibanding build-from-scratch: **±25–30% waktu M0–M2** (fondasi, chat, media) karena komponen infrastruktur sudah terbukti jalan di produksi CARAKA.

---

## 2. Posisi Terhadap Proyek yang Sudah Ada

### 2.1 Kenapa bukan fusi dengan CARAKA (menggantikan draft v2.0)

Draft PRD sebelumnya (`PRD-nexus-v2.0.md`) mengusulkan memfusikan ALTER dan CARAKA menjadi satu produk. Setelah dipertimbangkan ulang, pendekatan itu **ditolak** karena:

| Aspek | CARAKA | BISIK |
|---|---|---|
| Misi | Komunikasi darurat saat infrastruktur tumbang (offline-first) | Chat harian pengganti WA/Telegram (online-first, tanpa server) |
| Transport utama | Mesh lokal (Wi-Fi Aware/Direct/Nearby) — jangkauan fisik | Internet via Tor — jangkauan global |
| Persona | Responder bencana, relawan, warga terdampak | Pengguna mainstream privacy-conscious |
| Konteks pakai | Insidental (saat bencana/latihan) | Harian (menggantikan WA) |

Memaksakan keduanya dalam satu app menghasilkan produk yang membingungkan dua-duanya: pengguna WA tidak butuh SOS broadcast dan visualisasi mesh; responder bencana tidak butuh Tor. **Dua misi, dua produk, satu keluarga komponen.**

### 2.2 Apa yang diambil dari masing-masing

```
ALTER (Rust, TUI)                CARAKA (Kotlin, Android)
  │                                │
  │ filosofi & threat model        │ komponen kode konkret
  │ desain UX onboarding           │ (crypto infra, DB, QR, UI,
  │ desain file transfer (FT-01)   │  service pattern, outbox)
  │ pelajaran audit keamanan       │ pelajaran gap keamanan
  ▼                                ▼
              BISIK (Kotlin, Android, brand baru)
```

### 2.3 Pelajaran gap CARAKA yang TIDAK boleh terulang di BISIK

Audit source code CARAKA (6 Juli 2026) menemukan gap yang di BISIK harus benar sejak hari pertama:

1. **Kunci identitas privat di DataStore plaintext** (TODO belum dieksekusi di `IdentityManager.kt`) → BISIK: kunci identitas masuk **Android Keystore sejak M0**, bukan "TODO nanti"
2. **Test coverage ~2–5%** (klaim dokumen ~20%, realita ~5 file test, nol di area kritis) → BISIK: **coverage gate per milestone** — crypto/mailbox/session tidak boleh merge tanpa test
3. **Tanpa LICENSE hingga hari ini** → BISIK: LICENSE ditetapkan sebelum commit pertama (D-03)
4. **Dokumentasi lebih optimis dari kode** → BISIK: PRD mengikuti aturan CARAKA yang baik ("bila dokumen dan kode berbeda, kode yang benar") tapi dengan disiplin sinkronisasi yang ditegakkan di setiap rilis

---

## 3. Problem Statement

### 3.1 Masalah struktural messaging mainstream

Semua app chat populer punya satu titik kegagalan yang sama: **server milik perusahaan**. Bahkan dengan E2EE, server tetap tahu:

| Yang server tahu | Dampak |
|---|---|
| Siapa bicara dengan siapa | Sosial graph bisa dipetakan |
| Kapan dan seberapa sering | Behavioral profiling |
| Nomor telepon / email | Identitas nyata terhubung ke akun |
| Online/offline status | Pola aktivitas harian terlihat |
| Server bisa dipaksa otoritas | Data bisa diminta kapanpun |

### 3.2 Masalah app privacy yang sudah ada

| Pain point | Contoh |
|---|---|
| UX teknikal, intimidatif | Briar: harus paham Tor; Jami: DHT yang tidak reliable |
| Onboarding membingungkan | Session: "Session ID" tidak intuitif |
| Tidak ada offline messaging P2P | Briar butuh kedua peer online bersamaan |
| Notifikasi tidak reliable | Background P2P dibunuh Android Doze |
| Terlihat seperti "app hacker" | Stigma mencegah adopsi mainstream |

### 3.3 Pendekatan BISIK

**"Tor yang tidak terlihat."** Tor bukan fitur yang diaktifkan pengguna — Tor adalah infrastruktur bawah yang bekerja seperti WiFi bekerja: ada di sana, bukan sesuatu yang perlu dipikirkan.

```
App lain dengan Tor:
  [Buka app] → "Connecting to Tor... 47%" → [tunggu] → [chat]
                     ↑ pengguna menunggu dan sadar ada Tor

BISIK:
  [Buka app] → [onboarding: nama, backup, kontak pertama] → [chat]
                     ↑ Tor bootstrap selesai di background, user tidak tahu
```

---

## 4. Tujuan Produk

### 4.1 Goals

1. **UX kompetitif dengan WhatsApp** — onboarding <60 detik waktu aktif user; Tor bootstrap transparan
2. **E2EE kelas produksi** — Signal Protocol (X3DH + Double Ratchet) di atas Tor transport
3. **Tanpa server sentral** — tidak ada satu titik yang menyimpan sosial graph atau metadata komunikasi
4. **Offline messaging via Onion Mailbox** — pesan sampai walau penerima offline
5. **Grup chat terenkripsi** hingga 50 anggota (Sender Keys)
6. **Notifikasi reliable** tanpa mengekspos konten
7. **Open source (GPL)** sejak commit pertama

### 4.2 Non-Goals (v1)

| Item | Alasan |
|---|---|
| iOS / desktop | Android dulu; lainnya setelah stabil |
| Voice / video call | Latency Tor tidak cocok real-time; defer v2 |
| Multi-device sync | Sangat kompleks di arsitektur serverless; desain khusus v2 |
| Mesh/offline lokal (Wi-Fi Direct dsb.) | Itu misi CARAKA, bukan BISIK — lihat §2.1 |
| Mode transport pilihan / "matikan Tor" | Tor-only by design; tidak ada degradasi ke less-secure |
| Story / status feed | Attack surface metadata; bukan chat app |
| Vault dual-slot deniability (ALTER SEC-15) | Kompleksitas UX tinggi untuk mainstream; kandidat v2 untuk power user |

---

## 5. Target Pengguna

**Persona A — "Si Pengguna Alter"** (20–35, tech-savvy)
Sudah pakai Alter/Signal/Session; ingin ngajak teman & keluarga yang tidak mau app teknikal. Butuh: onboarding awam mudah, grup, media. Frustrasi: Alter tidak ada di Android; Session UX jelek.

**Persona B — "Si Privacy-Conscious Mainstream"** (25–40, profesional)
Peduli privasi setelah baca berita kebocoran data. Tidak mau belajar kriptografi — hanya mau "chat yang aman dari Meta/Google". Frustrasi: Signal masih butuh nomor telepon.

**Persona C — "Si Aktivis / Jurnalis"**
Butuh komunikasi aman dengan sumber. Butuh: tanpa nomor telepon, IP tidak terekspos, offline messaging. Frustrasi: Briar perlu keduanya online bersamaan.

**Sekunder:** developer yang self-host mailbox untuk tim; komunitas yang ingin keluar dari Discord/WA tanpa kehilangan kemudahan.

---

## 6. Model Ancaman

### 6.1 Adversary model

| Adversary | Kemampuan | Perlindungan |
|---|---|---|
| ISP / network monitoring | DPI, traffic metadata | ✅ Tor menyembunyikan semua traffic |
| Corporate surveillance | Analisis metadata komunikasi | ✅ Tidak ada server korporat |
| Server subpoena | Paksa perusahaan buka data | ✅ Tidak ada server sentral yang bisa disubpoena |
| IP correlation | Tahu kamu ngobrol dengan siapa | ✅ Onion-to-onion, IP tersembunyi |
| Device seizure (disk forensics) | Baca storage | ✅ SQLCipher + Android Keystore |

### 6.2 Yang TIDAK dilindungi (jujur)

- ⚠️ **Waktu aktivitas** — Tor guard node tahu kapan kamu online (mitigasi obfuscation: v2)
- ⚠️ **Traffic correlation** oleh adversary yang mengontrol banyak Tor node — batas Tor itu sendiri
- ⚠️ **FCM wakeup** — Google tahu device menerima wakeup signal (bukan konten, bukan pengirim); alternatif UnifiedPush di v2 untuk pengguna de-Googled
- ❌ **Device compromise** (malware/keylogger) — di luar scope app
- ❌ **Screenshot oleh penerima**, social engineering — kriptografi tidak melindungi dari manusia

---

## 7. Prinsip Desain

1. **Invisible security** — Tor di background, UX di depan; tidak ada kata "Tor"/"onion"/"circuit" di UI default
2. **Privacy by default, bukan by configuration** — tidak ada tombol "matikan Tor" atau "mode cepat tanpa enkripsi"
3. **Fail closed, bukan fail silent** — kegagalan koneksi diberi tahu dengan bahasa manusia ("Tidak bisa terhubung. Cek koneksi internet."), bukan error teknikal, dan tidak pernah diam-diam turun ke jalur less-secure
4. **Onboarding = waktu bootstrap Tor** — langkah setup yang bermakna mengisi 30–90 detik bootstrap
5. **Keamanan benar sejak hari pertama** — Keystore, LICENSE, test gate: bukan TODO (pelajaran §2.3)
6. **Adopsi, jangan reinvent** — komponen yang sudah terbukti di CARAKA/ALTER dipakai ulang (§9); energi tim fokus ke yang benar-benar baru (Tor transport, mailbox, ratchet integration)

---

## 8. Arsitektur Teknis

### 8.1 Gambaran besar

```
┌──────────────────────────────────────────────────────────────┐
│                      BISIK Android App                       │
│                                                              │
│  ┌─────────────┐  ┌──────────────────┐  ┌────────────────┐  │
│  │  Jetpack    │  │  Crypto Layer    │  │  Local Store   │  │
│  │  Compose UI │  │  libsignal:      │  │  Room +        │  │
│  │  (M3)       │  │  X3DH + Double   │  │  SQLCipher     │  │
│  │  ←§9 CARAKA │  │  Ratchet         │  │  ←§9 CARAKA    │  │
│  └─────────────┘  └──────────────────┘  └────────────────┘  │
│                                                              │
│  ┌────────────────────────────────────────────────────────┐ │
│  │              Tor Transport Layer                        │ │
│  │  ┌──────────────────┐  ┌─────────────────────────────┐ │ │
│  │  │ Tor client       │  │ Onion service (identitas +  │ │ │
│  │  │ (Orbot MVP →     │  │ inbox saat online)          │ │ │
│  │  │  bundled v1.1)   │  │                             │ │ │
│  │  └──────────────────┘  └─────────────────────────────┘ │ │
│  └────────────────────────────────────────────────────────┘ │
│                                                              │
│  ┌────────────────────────────────────────────────────────┐ │
│  │  BisikSyncService (foreground service + send-queue     │ │
│  │  retry/backoff — pola dari CARAKA, §9)                  │ │
│  └────────────────────────────────────────────────────────┘ │
└──────────────────────────────────────────────────────────────┘
                             │ Tor network
              ┌──────────────┴──────────────┐
              ▼                             ▼
     Peer .onion (online)         Onion Mailbox peer (offline)
```

### 8.2 Transport: Tor-only

Satu-satunya transport adalah Tor. Alasan (diwarisi dari analisis v1.1, tetap valid):

| Alasan | Penjelasan |
|---|---|
| Simplicity | Satu transport = satu trust model; tidak ada kebocoran karena "mode salah" |
| Konsistensi | Tidak ada jalan "lupa aktifkan Tor" — selalu aktif |
| UX | Tidak ada mode selector yang membingungkan |
| DNA ALTER | Tor sebagai fondasi, bukan pilihan |
| Latency | Cukup untuk chat teks (<500ms setelah circuit terbentuk); trade-off file besar dikomunikasikan jujur di UI |

### 8.3 Crypto stack (D-01)

```
Transport:      Tor onion service (semua traffic)
Identitas:      Ed25519 keypair → disimpan Android Keystore (M0, bukan TODO)
Key agreement:  X3DH — prekey bundle dipublikasikan ke mailbox sendiri,
                memungkinkan pesan pertama saat penerima offline
Ratcheting:     Double Ratchet (per-message forward secrecy)
Grup:           Sender Keys
Library:        libsignal-android (audited, maintained)
DB at rest:     SQLCipher, passphrase dibungkus Keystore
                (pola DatabasePassphraseManager CARAKA — §9)
```

**Catatan Noise_IK (ALTER):** tidak dibawa ke BISIK. Noise_IK mengasumsikan handshake interaktif (kedua pihak hadir) — cocok untuk model room-bound ALTER, tidak cocok untuk offline delivery via mailbox yang butuh key agreement asinkron. X3DH+prekeys dirancang persis untuk masalah ini. Selain itu `snow` belum diaudit formal (risiko R-06 ALTER), sedangkan libsignal sudah.

### 8.4 Tor client — opsi implementasi (divalidasi web search, 6 Juli 2026)

| Opsi | Cara | Pro | Kontra |
|---|---|---|---|
| **Orbot API** | Proxy SOCKS5 via app Orbot | Tercepat diimplementasi, proven | User harus install Orbot |
| **tor-android** (Guardian Project) | Bundle Tor binary + `TorService`, mengikuti Android lifecycle | Standalone | APK +~15MB, build native |
| **kmp-tor** | Kotlin Multiplatform embed Tor | API Kotlin native | Relatif baru, evaluasi maturity dulu |

**Rekomendasi (D-02):** MVP Orbot API → v1.1 evaluasi bundle.
*Sumber: [guardianproject/tor-android](https://github.com/guardianproject/tor-android), [guardianproject/orbot-android](https://github.com/guardianproject/orbot-android), [05nelsonm/kmp-tor](https://github.com/05nelsonm/kmp-tor), [TorService — Guardian Project](https://guardianproject.info/code/tor-android/).*

### 8.5 Onion Mailbox (offline messaging)

```
Setiap user BISIK punya:
  - Identity onion service (derived dari keypair; aktif saat app online)
  - Mailbox assignment (onion service pihak ketiga yang menyimpan ciphertext)

Peer online:   Pengirim → [Tor] → peer .onion langsung → decrypt → tampil
Peer offline:  Pengirim → [Tor] → mailbox .onion peer → simpan ciphertext
               Peer online → poll mailbox via Tor → ambil → decrypt → tampil
```

**Yang mailbox tahu:** ada ciphertext untuk ID tertentu, timestamp, ukuran.
**Yang mailbox TIDAK tahu:** pengirim (datang via Tor), isi (E2EE), identitas nyata siapapun.

- Mailbox default dioperasikan tim BISIK (D-04); self-host via Docker image sejak v1: `docker run bisik/mailbox:latest`
- Prekey bundle X3DH juga dipublikasikan ke mailbox → pesan pertama bisa dikirim ke orang yang sedang offline
- TTL default 7 hari (konfigurabel 1/7/30); setelah diambil device, salinan mailbox dihapus

### 8.6 Notifikasi push

```
Pengirim → [E2EE] → [Tor] → mailbox
Mailbox → FCM wakeup (zero content, hanya "ada pesan") → app terjaga
App → poll mailbox via Tor → ambil ciphertext → decrypt lokal → notif
```

Trade-off jujur: mailbox tahu FCM token device (bukan identitas nyata); Google tahu ada wakeup (bukan konten/pengirim). Alternatif v2: UnifiedPush untuk pengguna de-Googled, atau persistent Tor connection (battery cost lebih tinggi).

---

## 9. Peta Adopsi Komponen (Harvest Map)

Inti dari "tidak coding dari awal". Setiap baris terverifikasi ke source code CARAKA per 6 Juli 2026.

### 9.1 Diadopsi dari CARAKA (`E:\Project APP\CARAKA-APP\app\app\src\main\java\com\example\caraka\`)

| Komponen CARAKA | Path | Cara adopsi di BISIK |
|---|---|---|
| **DatabasePassphraseManager** — passphrase SQLCipher 32-byte dibungkus AES-256-GCM via Android Keystore + fallback | `crypto/DatabasePassphraseManager.kt` | **Adopsi hampir as-is** — komponen paling matang & langsung reusable |
| **Setup Room + SQLCipher** — `SQLiteDatabase.loadLibs()`, factory pattern, secure wipe | `data/local/CarakaDatabase.kt` | Adopsi pola + `secureWipe()`; skema tabel baru (§9.3) |
| **QrIdentityManager + ZXing** — encode/scan identitas (peerId, nama, pubkey) | `crypto/QrIdentityManager.kt` | Adopsi dengan skema URI baru `bisik://add?...` + payload prekey bundle |
| **CryptoManager (partial)** — wrapper Lazysodium: Ed25519 utils, BLAKE2b fingerprint | `crypto/CryptoManager.kt` | Adopsi util fingerprint/signing; **enkripsi sesi diganti libsignal** (bukan crypto_box statis — itu justru gap CARAKA) |
| **Design system Compose** — token Color/Type/Dimens/Shape/StatusColors, font bundling (Manrope/Inter/JetBrains Mono) | `ui/theme/` | Adopsi struktur token; **palet & identitas visual diganti total** (brand BISIK baru, bukan Telegram Blue) |
| **Chat UI** — bubble, input bar dengan penghitung karakter, long-press action, status ✓/✓✓ | `ui/screens/ChatScreen.kt` + `ui/components/` | Adaptasi — buang elemen mesh (indikator "✓✓ Mesh", flag anti-hoax) |
| **Onboarding tour + ProfileSetup** — 5 langkah replay-able, pembuatan identitas + role | `ui/screens/ProfileSetupScreen.kt` dkk. | Adaptasi ke flow onboarding-overlap-Tor (§11.1); buang konsep role otoritas |
| **Foreground service pattern** — `START_STICKY`, WakeLock/WifiLock, notifikasi persisten, queue-processor tick | `service/MeshForegroundService.kt` | Adaptasi jadi `BisikSyncService`: kelola koneksi Tor + polling mailbox + send-queue |
| **Outbox retry/backoff** — tabel outbox terpisah, retry berbatas (4×, backoff eksponensial 10s→90s + jitter), status delivery jujur (`DELIVERED` hanya dari ACK nyata), kuota + eviksi | `data/local/entity/OutboxEntity.kt`, `repository/MeshRepository.kt`, `network/MeshPolicy.kt` | Adopsi pola untuk **send-queue via Tor**: pesan keluar antri → kirim ke peer/mailbox → retry dengan backoff → status jujur di UI |
| **i18n + aksesibilitas** — struktur dual-locale ID/EN (~286 string), high-contrast, big-text, semantics, haptics | `res/values*`, `ui/` | Adopsi struktur & pola; string baru |
| **Konstanta kebijakan terpusat** — pola `MeshPolicy` (semua kuota/TTL/retry di satu file) | `network/MeshPolicy.kt` | Adopsi pola sebagai `BisikPolicy` |

### 9.2 TIDAK diadopsi dari CARAKA (out of scope BISIK)

Mesh transports (`WifiDirectManager`, `WifiAwareManager`, `NearbyTransport`, `LocalHotspotManager`), `MeshRouter`, SOS broadcast, FLAG anti-hoax protocol, Courier Mode fisik, visualisasi jaringan, konsep role otoritas — semuanya milik misi CARAKA (offline-first darurat), bukan misi BISIK.

### 9.3 Skema data: adaptasi, bukan copy

`MessageEntity`/`PeerEntity` CARAKA membawa field mesh (ttl, hopCount, flagCount, isRelayed, sosCategory, lat/lng). Skema BISIK dirancang baru dengan field yang relevan saja (sessionState ratchet, mailboxStatus, disappearTimer) — tapi meniru pola arsitektur yang sudah terbukti: entity + DAO + repository single-source-of-truth + StateFlow ke UI.

### 9.4 Diadopsi dari ALTER (`E:\Project APP\Alter`)

| Aset ALTER | Bentuk adopsi di BISIK |
|---|---|
| Filosofi & threat model (PRD v0.4, THREAT-MODEL.md) | Diwarisi langsung — bahasa & struktur threat model §6 |
| Desain file transfer FT-01 (chunked, SHA-256 E2E, cancel semantics, batas ukuran, timeout formula) | Referensi desain untuk CHAT-02 media sharing (§11.2) — desain sudah dipikirkan matang, tinggal port konsep ke Kotlin |
| Pelajaran audit keamanan (LAPORAN-AUDIT-KEAMANAN, SEC-01..15) | Checklist keamanan §10 memetakan item relevan (panic wipe, notification masking, dsb.) |
| Desain onboarding overlap Tor bootstrap (draft NEXUS v1.1 §8.3, §11.1 — timeline t=0s→t=43s) | Dipakai langsung sebagai spesifikasi ONBOARD-02 (§11.1) |
| Konsep invite code → dibuat visual | QR/link add-contact (§11.1) |
| Vault dual-slot deniability (SEC-15) | Kandidat fitur power-user v2 — tidak di v1 |

---

## 10. Spesifikasi Keamanan

### Tier 0 — Fondasi (tidak bisa ship tanpa ini)

| ID | Fitur | Catatan |
|---|---|---|
| SEC-01 | Tor-only transport; nol traffic non-Tor | Verifikasi Wireshark di AC |
| SEC-02 | X3DH + Double Ratchet (libsignal-android) | Per-message forward secrecy |
| SEC-03 | Identitas Ed25519 di **Android Keystore sejak M0** | Pelajaran gap CARAKA — bukan TODO |
| SEC-04 | Onion Mailbox untuk offline delivery | §8.5 |
| SEC-05 | Key pinning kontak; perubahan key = peringatan eksplisit | Cegah MITM |
| SEC-06 | SQLCipher + passphrase Keystore-wrapped | Adopsi `DatabasePassphraseManager` CARAKA |
| SEC-07 | Secure wipe | Adopsi pola `secureWipe()` CARAKA |
| SEC-08 | Tor circuit isolation per-kontak | Cegah korelasi antar percakapan |

### Tier 1 — High priority v1

| ID | Fitur |
|---|---|
| SEC-09 | Disappearing messages (timer per-chat) |
| SEC-10 | Screenshot prevention (FLAG_SECURE) + blur di task switcher |
| SEC-11 | Notification content masking (default: "Pesan baru" tanpa nama/isi) |
| SEC-12 | App lock (biometrik/PIN) |
| SEC-13 | Mailbox TTL (default 7 hari) |
| SEC-14 | Panic button — hapus semua data <2 detik (konsep SEC-11 ALTER) |

### Tier 2 — Post-MVP

| ID | Fitur |
|---|---|
| SEC-15 | Tor bridge/obfs4/Snowflake (bypass sensor Tor) |
| SEC-16 | Safety number / QR verify tatap muka |
| SEC-17 | Sealed sender di mailbox |
| SEC-18 | UnifiedPush (alternatif FCM untuk de-Googled) |
| SEC-19 | Vault dual-slot deniability (warisan ALTER — power user) |

### Quality gate (pelajaran §2.3, berlaku semua milestone)

- Coverage minimum area kritis (crypto session, mailbox client, send-queue): **>70%** sebelum milestone dinyatakan selesai
- CI: build + test + `gradle dependencyCheck` di setiap PR
- Dokumen mengikuti kode — sinkronisasi PRD wajib di setiap rilis

---

## 11. Spesifikasi Fitur

### 11.1 Identitas & Onboarding

- **ONBOARD-01** — Generate Ed25519 keypair (<1 detik, background) → Keystore. Tanpa nomor telepon/email. Display name bebas (pseudonym ok).
- **ONBOARD-02** — **Tor bootstrap transparan**: bootstrap mulai saat app pertama dibuka; layar onboarding (nama → backup → kontak pertama) mengisi 30–90 detik bootstrap. Jika belum siap saat onboarding selesai: animasi "Menyiapkan koneksi aman..." — bukan persentase teknikal. (Timeline detail: draft NEXUS v1.1 §11.1, dipakai as-is.)
- **ONBOARD-03** — Backup identitas: 12-kata seed phrase atau file terenkripsi. Ditempatkan di tengah onboarding (mengisi waktu bootstrap).
- **ONBOARD-04** — Add kontak pertama: QR code / link `bisik://add?key=BASE64&name=NAME`. QR engine diadopsi dari `QrIdentityManager` CARAKA.
- **ONBOARD-05** — Tidak boleh ada: verifikasi email/telepon, captcha, ToS blocking, layar loading Tor kosong.

### 11.2 Chat 1-on-1

- **CHAT-01** — Teks: markdown ringan, emoji reactions, reply quote, status ✓/✓✓/dibaca. UI bubble diadaptasi dari `ChatScreen` CARAKA.
- **CHAT-02** — Media: gambar hingga 50 MB, file hingga 2 GB chunked (desain FT-01 ALTER: chunk + SHA-256 E2E + cancel bersih + progress). Trade-off Tor untuk file besar dikomunikasikan di UI.
- **CHAT-03** — Disappearing messages: Off/24j/7h/30h, sinkron dua sisi.
- **CHAT-04** — Pesan suara hingga 5 menit, waveform inline.
- **CHAT-05** — Indikator koneksi: ikon 🔒 generik di header (bukan label "Tor"); banner human-readable saat terputus. Settings > Advanced menyediakan detail teknikal untuk power user.

### 11.3 Grup Chat

- **GROUP-01** — Hingga 50 anggota; admin controls (add/remove + key rotation, promote, link undangan revocable).
- **GROUP-02** — Sender Keys: anggota baru tidak bisa baca history; anggota keluar memicu rotasi.
- **GROUP-03** — Transport: pesan grup dikirim ke mailbox masing-masing anggota via Tor — **tidak ada group server**, tidak ada satu titik yang tahu seluruh anggota.

### 11.4 Onion Mailbox

- **MAILBOX-01** — Default dioperasikan tim BISIK (D-04), open source, TTL 7 hari.
- **MAILBOX-02** — Self-host: Docker image + dokumentasi <5 menit setup; alamat mailbox diganti di Settings > Advanced.
- **MAILBOX-03** — Menyimpan prekey bundle X3DH (agar pesan pertama bisa masuk saat offline) + ciphertext antrian.

### 11.5 Notifikasi

- **NOTIF-01** — FCM wakeup zero-content → poll mailbox via Tor → decrypt lokal → notif.
- **NOTIF-02** — Masking default; opt-in tampilkan nama pengirim.
- **NOTIF-03** — Battery optimization whitelist guide saat onboarding; `BisikSyncService` foreground minimal (pola CARAKA).

---

## 12. Milestone & Roadmap

Estimasi kasar, perlu validasi kapasitas tim (OQ-04). Penghematan vs build-from-scratch terkonsentrasi di M0–M2 (komponen §9 sudah ada).

### M0 — Fondasi (Minggu 1–4) *(v1.1 estimasi 5 minggu → 4 karena harvest)*

```
[ ] Repo baru + LICENSE (D-03) + CI (build/test/dependency-check)
[ ] Harvest §9.1: DatabasePassphraseManager, setup Room+SQLCipher, QR manager,
    design tokens (rebrand), pola foreground service — port & rename ke paket bisik
[ ] Ed25519 keypair → Android Keystore (SEC-03)
[ ] libsignal-android: X3DH + Double Ratchet integration
[ ] Tor via Orbot API (D-02): SOCKS5 + onion service bootstrap
[ ] Onboarding flow skeleton (overlap Tor bootstrap)
```

**AC-M0:** keypair Keystore-backed tidak bisa diekstrak; Tor bootstrap + onion service aktif; X3DH antara 2 emulator sukses; Double Ratchet roundtrip 1000+ pesan; onboarding tanpa layar tunggu kosong; **coverage crypto layer >70%**.

### M1 — Mailbox + Chat 1-on-1 (Minggu 5–11)

```
[ ] Mailbox server (Kotlin/Ktor, .onion-only) + Docker image
[ ] Mailbox client + prekey publishing
[ ] Send-queue dengan retry/backoff (pola outbox CARAKA §9.1)
[ ] Chat screen (adaptasi ChatScreen CARAKA), status delivery jujur
[ ] QR add-contact end-to-end
[ ] FCM wakeup
```

**AC-M1:** pesan ke peer offline tersampaikan <30 detik setelah ia online; onboarding aktif <60 detik; notif tanpa konten di preview; QR add-contact <30 detik; tidak ada kata "Tor" di UI user biasa.

### M2 — Media + File Transfer (Minggu 12–17)

```
[ ] Gambar ≤50 MB, file ≤2 GB chunked (desain FT-01 ALTER)
[ ] Progress + cancel bersih + SHA-256 verify
[ ] Pesan suara
```

**AC-M2:** file 500 MB via Tor SHA-256 match; cancel = tidak ada partial file; voice note 5 menit ok.

### M3 — Grup (Minggu 18–24)

```
[ ] Sender Keys + admin controls + link undangan revocable
[ ] Mention & reply grup
```

**AC-M3:** anggota keluar → rotasi → tidak bisa baca pesan baru; anggota baru tidak bisa baca history; grup 50 anggota × 500 pesan: 0 hilang, 0 duplikat.

### M4 — Hardening & Rilis (Minggu 25–30)

```
[ ] App lock, disappearing messages, FLAG_SECURE, masking, panic button
[ ] Safety number / QR verify
[ ] Evaluasi bundle Tor (tor-android / kmp-tor) menggantikan Orbot requirement
[ ] Audit keamanan eksternal → 0 critical/high open
[ ] Play Store submission + rilis open source
```

**AC-M4:** Wireshark: nol traffic non-Tor; audit eksternal bersih; panic <2 detik.

**Total: ~30 minggu** (vs 36 minggu build-from-scratch di draft v1.1) — penghematan dari harvest §9, dengan quality gate yang justru lebih ketat.

---

## 13. Stack Teknologi

### 13.1 Android

| Komponen | Teknologi | Asal |
|---|---|---|
| Language | Kotlin 2.x | — |
| UI | Jetpack Compose + Material 3 | Struktur token dari CARAKA, brand baru |
| Async | Coroutines + Flow | Pola CARAKA (MVVM + StateFlow) |
| DI | Hilt | Baru (CARAKA manual DI; untuk proyek baru Hilt lebih maintainable) |
| DB | Room + SQLCipher | Setup + passphrase manager dari CARAKA |
| Crypto sesi | libsignal-android | Baru (D-01) |
| Crypto util | Lazysodium (Ed25519 util, BLAKE2b fingerprint) | Dari CARAKA |
| Tor | Orbot SOCKS5 (MVP) → tor-android/kmp-tor (v1.1) | Baru (D-02) |
| Push | FCM wakeup-only → + UnifiedPush (v2) | — |
| Key storage | Android Keystore | Sejak M0 |
| QR | ZXing | Dari CARAKA |
| Min SDK | 26 (Android 8.0) | Selaras CARAKA |

### 13.2 Mailbox server

| Komponen | Teknologi |
|---|---|
| Language | Kotlin (Ktor) |
| Akses | Hanya .onion — tidak ada clearnet endpoint |
| Storage | SQLite (ciphertext + prekey bundle saja) |
| Auth | Ed25519 signature — tanpa username/password |
| Deploy | Docker + Tor hidden service config |

---

## 14. Model Bisnis

| Tier | Harga | Fitur |
|---|---|---|
| **Free** | Gratis | Chat 1-on-1, grup ≤20, mailbox default, media ≤50 MB |
| **Premium** | IDR 30.000/bulan | Grup ≤200, media ≤2 GB, custom mailbox, prioritas support |
| **Team** | IDR 150.000/bulan (5 user) | Premium + self-host mailbox support + admin panel |

**Tidak akan pernah:** jual data, iklan profiling, analitik perilaku, scan konten.

---

## 15. Risiko & Mitigasi

| Risiko | Prob. | Dampak | Mitigasi |
|---|---|---|---|
| **Network effect** — chat app baru susah tumbuh | Tinggi | Tinggi | Onboarding 0-friction; share link via WA; komunitas Alter sebagai early adopter |
| **Android Doze membunuh background** | Tinggi | Tinggi | FCM wakeup + whitelist guide + foreground service minimal (pola CARAKA yang sudah terbukti) |
| **Orbot tidak terinstall (MVP)** | Sedang | Tinggi | Deteksi + prompt install; v1.1 bundle Tor |
| **Harvest CARAKA butuh adaptasi lebih besar dari estimasi** | Sedang | Sedang | Komponen §9.1 sudah diverifikasi ke kode nyata (bukan estimasi dari dokumen); fallback: tulis ulang komponen kecil, tetap lebih murah dari full scratch |
| **Tor lambat untuk file besar** | Tinggi | Sedang | Komunikasi jujur di UI |
| **Play Store reject** (kebijakan enkripsi/anonimitas) | Sedang | Tinggi | Review policy sebelum submit; jalur F-Droid + APK direct sebagai fallback distribusi |
| **Tor diblokir di beberapa negara** | Sedang | Sedang (target awal Indonesia — Tor tidak diblokir) | v2: bridge/obfs4/Snowflake (SEC-15) |
| **Mailbox default jadi beban ops** | Sedang | Sedang | Arsitektur self-host sejak v1; biaya VPS masuk model Premium |

---

## 16. Silsilah Proyek

| Aspek | ALTER | CARAKA | **BISIK** |
|---|---|---|---|
| Platform | Terminal (TUI) | Android | Android |
| Bahasa | Rust | Kotlin | Kotlin |
| Misi | Chat P2P ephemeral untuk power user | Komunikasi darurat offline-first | **Chat harian tanpa server untuk semua orang** |
| Transport | Tor + LAN | Mesh lokal (Aware/Direct/Nearby) | **Tor-only** |
| Crypto | Noise_IK | crypto_box statis | **X3DH + Double Ratchet (libsignal)** |
| Offline messaging | Tidak ada | DTN mesh + kurir fisik | **Onion Mailbox** |
| Status | v0.5.8, jalan terus | v4.0, jalan terus | **Proyek baru — PRD ini** |
| Relasi ke BISIK | Donor filosofi & desain | Donor komponen kode (§9) | — |

---

## 17. Open Questions

| ID | Pertanyaan | Prioritas |
|---|---|---|
| OQ-01 | Konfirmasi final nama "BISIK" + cek ketersediaan domain/handle/Play Store | Tinggi |
| OQ-02 | Repo baru di mana — GitHub org baru atau akun existing (0xAre)? | Tinggi |
| OQ-03 | Identitas visual brand (logo, palet menggantikan token CARAKA) — dikerjakan kapan? | Sedang |
| OQ-04 | Kapasitas tim: solo atau ada tambahan? Menentukan realisme estimasi §12 | Tinggi |
| OQ-05 | Mailbox default: spesifikasi VPS + estimasi biaya bulanan operasional | Sedang |
| OQ-06 | Monetisasi dari launch atau free-first untuk traction? | Sedang |
| OQ-07 | Distribusi beta: Play Internal Testing, F-Droid, atau APK direct? | Sedang |
| OQ-08 | Bahasa app: ID+EN sejak awal (struktur i18n CARAKA memudahkan ini) atau ID dulu? | Rendah |

---

## 18. Changelog

**v1.0** — 6 Juli 2026: Dokumen awal PRD BISIK. Menggantikan seluruh lini draft NEXUS (v1.0/v1.1 build-from-scratch; v2.0 fusi ALTER×CARAKA). Keputusan arah: proyek & brand baru, chat online serverless via Tor, mengadopsi komponen terverifikasi dari CARAKA (§9) dan filosofi/desain dari ALTER — tanpa menggabungkan misi produk keduanya.
**v1.0 (update hari yang sama)** — 6 Juli 2026: D-01 s/d D-04 di-approve user sesuai rekomendasi → status LOCKED. Stack final: libsignal-android, Orbot API (MVP), GPL-3.0, mailbox default dioperasikan tim + opsi self-host.

---

*"Bicara tanpa didengar siapa pun." — Diwarisi dari ALTER: privasi bukan tentang menyembunyikan sesuatu, tapi tentang melindungi sesuatu. Dipelajari dari CARAKA: infrastruktur yang baik adalah yang sudah terbukti jalan.*
