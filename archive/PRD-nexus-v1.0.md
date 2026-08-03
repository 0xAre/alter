# PRD: NEXUS — Privacy-First Android Chat, Untuk Semua Orang

> **Status dokumen:** Draft v1.1
> **Tanggal v1.0:** 6 Juli 2026
> **Tanggal v1.1:** 6 Juli 2026
> **Proyek:** **NEXUS** *(nama kerja — lihat OQ-01)*
> **Inspirasi:** ALTER v0.5.8 — filosofi kriptografi ALTER, dibangun ulang untuk Android mainstream
> **Changelog v1.1:** Transport disederhanakan ke **Tor-only**. Tor bootstrap berjalan di background selama onboarding — user tidak pernah menunggu, tidak perlu tahu. Semua referensi Direct P2P, STUN/TURN, WebRTC, Privacy Spectrum, dan mode selector dihapus.

---

## 1. Ringkasan Eksekutif

**NEXUS** adalah aplikasi chat Android yang membawa filosofi ALTER — *enkripsi end-to-end tanpa server yang bisa diretas, disita, atau disurveil* — ke dalam format yang bisa dipakai siapapun.

Jika ALTER adalah "walkie-talkie terenkripsi untuk para ahli," maka NEXUS adalah "WhatsApp tanpa server, tanpa jejakmu di mana pun."

**Differensiator inti:**
- **Tor by default, invisible** — semua traffic lewat Tor onion network. Pengguna tidak perlu tahu, tidak perlu setting apapun
- **Onboarding mengisi waktu Tor bootstrap** — user sibuk setup nama, backup key, dll. sementara Tor siap di background
- **Onion Mailbox** — setiap device punya onion service permanen; pesan dikirim ke sana saat penerima offline
- **Tanpa nomor telepon, tanpa email** — identitas berbasis kriptografi murni
- **Open source, self-auditable** — kode terbuka; tidak ada black box

**Yang membedakan dari Signal/WhatsApp/Session:**

| App | Server yang Tahu Kamu | Transport |
|---|---|---|
| WhatsApp | Meta (siapa, kapan, dengan siapa) | Cleartext ke server Meta |
| Signal | Signal Foundation (siapa, kapan, dengan siapa) | TLS ke server Signal |
| Session | Node operators (routing metadata) | Onion routing (mirip Tor) |
| **NEXUS** | **Tidak ada** | **Tor onion service end-to-end** |

**Trade-off yang jujur diakui:** Pesan pertama dalam satu sesi butuh beberapa detik (Tor circuit build). Ini waktu yang sama yang dipakai untuk animasi/transisi UI — pengguna tidak akan merasakannya sebagai hambatan.

---

## 2. Problem Statement

### 2.1 Masalah Struktural Messaging Mainstream

Semua aplikasi chat populer — WhatsApp, Telegram, bahkan Signal — punya **satu titik kegagalan struktural yang sama**: server milik perusahaan.

Bahkan dengan enkripsi end-to-end, server tersebut tetap:

| Yang Server Tahu | Dampak |
|---|---|
| Siapa bicara dengan siapa (metadata sosial graph) | Bisa dipeta jaringan sosial pengguna |
| Kapan dan seberapa sering | Traffic pattern = behavioral profiling |
| Nomor telepon / email | Identitas nyata terhubung ke akun |
| Online/offline status | Aktivitas harian terlihat |
| Server bisa dipaksa otoritas hukum | Data historis bisa diminta kapanpun |

### 2.2 Masalah App Privacy Existing

App privacy-first yang sudah ada juga punya masalah serius:

| Pain Point | Contoh Konkret |
|---|---|
| UX teknikal dan intimidatif | Briar: harus paham apa itu Tor |
| Onboarding membingungkan | Session: "Session ID" tidak intuitif |
| Notifikasi tidak reliable | Background P2P dimatikan Android Doze |
| Tidak ada offline messaging | Alter: peer harus online bersamaan |
| Tidak ada grup chat layak | Jami, Briar: grup unstable |
| Terlihat seperti "app hacker" | Stigma mencegah adopsi mainstream |

### 2.3 Pendekatan NEXUS

**"Tor yang tidak terlihat"** — Tor bukan fitur yang harus diaktifkan pengguna. Tor adalah infrastruktur bawah yang bekerja seperti WiFi bekerja: ada di sana, bukan sesuatu yang perlu dipikirkan.

```
App lain dengan Tor:
  [Buka App] → "Menghubungkan ke Tor... 47%..." → [Tunggu] → [Bisa Chat]
                    ↑ pengguna menunggu dan sadar ada Tor

NEXUS:
  [Buka App] → [Onboarding: nama, backup, dll] → [Selesai → Chat]
                              ↑ Tor sudah siap di background, user tidak tahu
```

---

## 3. Tujuan Produk

### 3.1 Goals

1. **UX yang kompetitif** dengan WhatsApp — onboarding <60 detik aktif user; Tor bootstrap transparan
2. **Enkripsi E2E kelas produksi** — Signal Protocol (Double Ratchet) di atas Tor transport
3. **Tor-only transport** — semua traffic lewat Tor; tidak ada kebocoran IP ke siapapun
4. **Offline messaging via Onion Mailbox** — setiap user punya onion service permanen sebagai kotak pesan
5. **Grup chat terenkripsi** hingga 50 orang menggunakan Sender Keys
6. **Push notification reliable** tanpa mengekspos konten pesan
7. **Open source** — kode bisa diaudit siapapun

### 3.2 Non-Goals (v1 — sengaja TIDAK dikerjakan)

| Item | Alasan |
|---|---|
| iOS app | Fokus Android dulu |
| Desktop client | Setelah Android stabil |
| Voice / video call | Tor latency tidak cocok untuk real-time; defer v2 |
| Multi-device sync | Kompleks di Tor architecture; desain khusus v2 |
| Story / status feed | Attack surface metadata; bukan chat app |
| Bot API / webhook | Enterprise scope; defer |
| Mode transport pilihan (cleartext/relay) | Desain sengaja Tor-only; tidak ada degradasi ke less-secure |
| Pilihan "matikan Tor" | Bertentangan dengan prinsip: Tor bukan fitur, Tor adalah fondasi |

---

## 4. Target Pengguna

### 4.1 Persona Primer

**Persona A: "Si Pengguna Alter"**
- Umur: 20–35, tech-savvy
- Sudah pakai Alter / Signal / Session
- Ingin ngajak teman/keluarga pakai app yang sama tapi mereka tidak mau yang teknikal
- Kebutuhan: onboarding teman awam mudah, grup chat, media sharing, mobile-friendly
- Frustrasi: Alter tidak ada di Android; Session UX jelek; Briar butuh keduanya online

**Persona B: "Si Privacy-Conscious Mainstream"**
- Umur: 25–40, profesional, campuran gender
- Peduli privasi setelah baca berita kebocoran data atau policy update WhatsApp
- Tidak ingin belajar kriptografi, hanya ingin "chat yang aman dari Meta/Google"
- Kebutuhan: familiar UX, notifikasi kerja, grup bisa, media bisa
- Frustrasi: WhatsApp = Meta, Telegram tidak E2E by default, Signal butuh nomor telepon

**Persona C: "Si Aktivis / Jurnalis"**
- Umur: beragam, kebutuhan privasi tinggi
- Butuh komunikasi aman dengan sumber atau rekan kerja
- Kebutuhan: tanpa nomor telepon, IP tidak terekspos, offline messaging
- Frustrasi: Signal butuh server Signal; Briar perlu keduanya online bersamaan

### 4.2 Persona Sekunder

- Developer yang ingin self-host onion mailbox untuk tim
- Komunitas online yang ingin alternative Discord yang privat dan tidak terhubung identitas nyata
- Keluarga yang mau keluar dari WhatsApp tanpa kehilangan kemudahan

---

## 5. Model Ancaman (Threat Model)

### 5.1 Adversary Model

**NEXUS menarget adversary mid-level hingga state-level** — lebih ambisius dari aplikasi mainstream, tapi lebih accessible dari Alter.

| Adversary | Kemampuan | Status Perlindungan |
|---|---|---|
| ISP / Network monitoring | DPI, traffic metadata | ✅ Tor menyembunyikan semua traffic |
| Data broker | Profiling berdasarkan traffic | ✅ Tidak ada cleartext keluar |
| Corporate surveillance (Meta, Google) | Analisis metadata komunikasi | ✅ Tidak ada server korporat yang terlibat |
| Server subpoena | Paksa perusahaan buka data | ✅ Tidak ada server sentral yang bisa disubpoena |
| Network-level IP correlation | Tahu kamu ngobrol dengan siapa | ✅ Tor hides IP, onion-to-onion |
| Physical device seizure (disk forensics) | Baca database dari storage | ✅ SQLCipher + Android Keystore |

### 5.2 Yang Dilindungi

- ✅ **Isi pesan** — Signal E2EE; tidak pernah bisa dibaca relay, Tor node, atau siapapun
- ✅ **Metadata pengirim** — Tor menyembunyikan IP pengirim dari relay/onion mailbox
- ✅ **Identitas** — tidak ada nomor telepon/email yang terhubung ke akun
- ✅ **Sosial graph** — tidak ada server yang tahu siapa berkomunikasi dengan siapa
- ✅ **ISP visibility** — ISP hanya melihat traffic Tor (ciphertext, tidak tahu ke mana)

### 5.3 Yang Tidak Dilindungi (Jujur)

- ⚠️ **Waktu aktivitas** — Tor guard node tahu kapan kamu online (mitigasi: Tor traffic obfuscation, v2)
- ⚠️ **Traffic correlation attack** — adversary yang kontrol banyak Tor node bisa korelasikan (ini batas Tor itu sendiri, bukan kelemahan NEXUS)
- ❌ **Device compromise** — malware/keylogger di Android = semua terekspos; di luar scope app
- ❌ **Screenshot oleh penerima** — tidak ada yang bisa mencegah ini sepenuhnya
- ❌ **Social engineering** — kriptografi tidak melindungi dari pengguna yang tertipu

---

## 6. Prinsip Desain

### 6.1 "Invisible Security"

> Tor bukan fitur yang bisa dimatikan. Tor adalah fondasi, seperti HTTPS adalah fondasi browser. Pengguna tidak perlu tahu atau peduli.

1. **Tor di background, UX di depan** — pengguna tidak pernah melihat "Menghubungkan ke Tor..."
2. **Privacy by default, bukan by configuration** — Tor aktif dari detik pertama install, tanpa setting
3. **Fail closed, tidak fail silent** — kalau Tor tidak bisa connect, app memberi tahu dengan bahasa human ("Tidak bisa menghubungkan. Cek koneksi internet.") bukan error teknikal
4. **Tidak ada mode "less secure"** — tidak ada tombol "matikan Tor" atau "mode cepat tanpa enkripsi"
5. **Open source dan auditable** — kode publik; tidak ada magic box

### 6.2 UX Principles

1. **Waktu aktif onboarding < 60 detik** — yang dihitung adalah waktu user aktif mengisi/interaksi, bukan waktu Tor bootstrap
2. **Tor bootstrap = onboarding time** — desain onboarding sengaja selama Tor butuh waktu: sempurna diisi dengan langkah setup yang bermakna
3. **QR code sebagai bahasa kontak** — tidak ada "pubkey string yang harus dicopy-paste"
4. **Familiar patterns** — bubble chat seperti WhatsApp; tidak perlu belajar ulang
5. **Bahasa human untuk error** — "Tidak bisa terhubung" bukan "Tor bootstrap failed at consensus fetch"
6. **No waiting screen** — tidak ada layar kosong yang hanya menampilkan loading bar Tor

### 6.3 Arsitektur Principles

1. **Transport adalah Tor, bukan pilihan** — lapisan kriptografi berasumsi Tor sebagai transport
2. **Onion Mailbox sebagai offline store** — setiap user punya onion service permanen; pesan dikirim ke sana saat offline
3. **Self-hostable Onion Mailbox** — mailbox default bisa diganti dengan onion service milik sendiri
4. **Lokal-first** — semua pesan disimpan lokal; tidak ada cloud sync

---

## 7. Spesifikasi Keamanan

### Tier 0 — Wajib, fondasi (tidak bisa ship tanpa ini)

| ID | Fitur | Justifikasi |
|---|---|---|
| SEC-01 | Tor-only transport (semua traffic via Tor) | Tidak ada IP leak; tidak ada cleartext ke internet |
| SEC-02 | Signal Double Ratchet E2EE | Per-message forward secrecy; proteksi konten di semua hop |
| SEC-03 | Identitas = Ed25519 keypair (bukan nomor telepon) | Identitas kriptografi murni |
| SEC-04 | Onion Mailbox untuk offline delivery | Pesan bisa diterima saat offline via onion service permanen |
| SEC-05 | Key pinning kontak | Cegah MITM; perubahan key = peringatan eksplisit |
| SEC-06 | Enkripsi database lokal (SQLCipher) | Database tidak bisa dibaca tanpa key meski disk dicuri |
| SEC-07 | Secure key storage (Android Keystore) | Key tidak bisa diekstrak dari device |
| SEC-08 | Tor circuit isolation per-kontak | Cegah korelasi traffic antar konversasi berbeda |

### Tier 1 — High priority, v1

| ID | Fitur | Justifikasi |
|---|---|---|
| SEC-09 | Disappearing messages (timer) | Pesan auto-hapus dari kedua sisi |
| SEC-10 | Screenshot prevention (FLAG_SECURE) | Minimal hambatan screenshot |
| SEC-11 | Notification content masking | Preview notif tidak tampilkan isi pesan |
| SEC-12 | App lock (biometric / PIN) | Perlindungan akses fisik |
| SEC-13 | Mailbox TTL (Time-To-Live) | Pesan di mailbox auto-hapus; default 7 hari |
| SEC-14 | Panic button | Hapus semua data NEXUS seketika |

### Tier 2 — Nice to have, post-MVP

| ID | Fitur | Justifikasi |
|---|---|---|
| SEC-15 | Tor traffic obfuscation (obfs4/Snowflake) | Bypass DPI yang mendeteksi Tor |
| SEC-16 | Safety number / QR verify | Verifikasi identitas tatap muka |
| SEC-17 | Sealed sender di Mailbox | Mailbox tidak tahu siapa pengirim pesan |
| SEC-18 | Screen security (blurry app switcher) | Cegah konten terbaca di task switcher Android |

---

## 8. Arsitektur Teknis

### 8.1 Gambaran Besar

```
┌─────────────────────────────────────────────────────────────┐
│                     NEXUS Android App                       │
│                                                             │
│  ┌──────────────┐  ┌──────────────────┐  ┌──────────────┐  │
│  │  Jetpack     │  │   Crypto Layer   │  │ Local Store  │  │
│  │  Compose UI  │  │ Signal Protocol  │  │    Room +    │  │
│  │  + M3 Design │  │ Double Ratchet   │  │  SQLCipher   │  │
│  └──────────────┘  └──────────────────┘  └──────────────┘  │
│                                                             │
│  ┌─────────────────────────────────────────────────────┐   │
│  │                  Tor Transport Layer                 │   │
│  │                                                      │   │
│  │   ┌────────────────────┐  ┌───────────────────────┐ │   │
│  │   │  Tor Client        │  │  Onion Service        │ │   │
│  │   │  (embedded /       │  │  (Mailbox permanen    │ │   │
│  │   │   via Orbot API)   │  │   untuk terima pesan) │ │   │
│  │   └────────────────────┘  └───────────────────────┘ │   │
│  └─────────────────────────────────────────────────────┘   │
└─────────────────────────────────────────────────────────────┘
                              │
                    ┌─────────▼──────────┐
                    │    Tor Network     │
                    │  (onion routing)   │
                    └─────────┬──────────┘
                              │
                    ┌─────────▼──────────┐
                    │  Peer Onion Service │
                    │  (atau Mailbox peer)│
                    └────────────────────┘
```

### 8.2 Transport: Tor-Only

**Tidak ada pilihan transport.** Satu-satunya transport adalah Tor.

```
Semua pesan keluar → [Signal E2EE encrypt] → [Tor circuit] → [Peer .onion]
Semua pesan masuk  → [.onion kita] → [Tor circuit] → [Signal E2EE decrypt]
```

**Mengapa Tor-only (bukan hybrid)?**

| Alasan | Penjelasan |
|---|---|
| **Simplicity** | Satu transport = satu trust model; tidak ada kebocoran karena "mode salah" |
| **Konsistensi keamanan** | Tidak ada jalan untuk "lupa aktifkan Tor" — selalu aktif |
| **UX lebih bersih** | Tidak ada mode selector yang membingungkan pengguna awam |
| **DNA ALTER** | ALTER pakai Tor-only; NEXUS mengangkat filosofi yang sama ke mobile |
| **Latency acceptable** | Tor cukup cepat untuk chat teks (<500ms setelah circuit terbentuk) |

**Satu catatan trade-off yang jujur:** file transfer besar (>10MB) akan terasa lebih lambat via Tor. Ini dikomunikasikan dalam UI ("Transfer besar mungkin membutuhkan waktu lebih lama").

### 8.3 Tor Bootstrap & Onboarding — Desain Konkrit

**Problem:** Tor butuh waktu 30–90 detik untuk bootstrap (consensus fetch, circuit build).
**Solusi:** Isi waktu itu dengan langkah onboarding yang bermakna.

```
Timeline:

t=0s   [App dibuka pertama kali]
       → Background: mulai Tor bootstrap
       → Foreground: tampilkan Splash + Welcome screen (5 detik)

t=5s   → Background: Tor fetching consensus...
       → Foreground: "Pilih nama display" (15–20 detik pengisian user)

t=25s  → Background: Tor building circuits...
       → Foreground: "Backup identitas kamu" (seed phrase, 20–30 detik)

t=50s  → Background: Tor ready (biasanya selesai di sini)
       → Foreground: "Siap! Onion address kamu aktif."
       → Transisi ke chat list

Jika Tor belum selesai saat onboarding selesai:
       → Tampilkan animasi "Menyiapkan koneksi aman..." (< 10 detik)
       → Bukan loading bar teknikal — animasi grafis yang menarik
```

**Bahasa UI yang digunakan (bukan teknikal):**
- ❌ "Menghubungkan ke jaringan Tor... Fetching consensus..."
- ✅ "Menyiapkan koneksi aman..." / "Hampir siap..."
- ❌ "Tor bootstrap 73%"
- ✅ [Animasi partikel/lingkaran yang menandakan "sedang terhubung"]

### 8.4 Onion Mailbox (Offline Messaging)

**Masalah klasik P2P:** bagaimana pesan tersampaikan saat penerima offline?

**Solusi NEXUS — Onion Mailbox:**

```
Setiap user NEXUS punya:
  - Identity onion service (.onion permanen = derived dari keypair)
  - Mailbox onion service (.onion terpisah = untuk terima pesan offline)

Saat peer online:
  Pengirim → [Tor] → Peer .onion langsung → Peer decrypt → Tampil

Saat peer offline:
  Pengirim → [Tor] → Mailbox .onion peer → [Simpan encrypted]
  Peer online → Poll mailbox → Ambil pesan → Decrypt → Tampil
```

**Yang Mailbox tahu:**
- Ada ciphertext untuk onion ID tertentu
- Kapan pesan datang (timestamp)
- Ukuran ciphertext

**Yang Mailbox TIDAK tahu:**
- Siapa pengirim (traffic datang via Tor, IP tersembunyi)
- Isi pesan (E2EE Signal Protocol)

**Default Mailbox:** dioperasikan tim NEXUS, open source
**Self-host Mailbox:** Docker image; onion address bisa dikustomisasi:
```bash
docker run -p 8080:8080 nexusapp/mailbox:latest
```

### 8.5 Crypto Stack

```
Transport:       Tor onion service (semua traffic)
Identitas:       Ed25519 keypair (→ X25519 untuk Signal DH)
Key Agreement:   X3DH (Extended Triple Diffie-Hellman)
Ratcheting:      Double Ratchet (per-message forward secrecy)
AEAD:            AES-256-GCM
KDF:             HKDF-SHA256
Grup:            Sender Keys (model Signal grup)
Library:         libsignal-android
DB:              SQLCipher (key dari Android Keystore)
```

**Catatan Noise_IK:** Noise_IK dari ALTER tidak dipakai di NEXUS karena Double Ratchet memberikan per-message forward secrecy yang lebih kuat untuk model offline messaging. Tor menggantikan fungsi transport layer Noise.

### 8.6 Notifikasi Push

**Tantangan:** Tor tidak bisa menerima push notification dari Google FCM secara langsung karena FCM butuh IP reachability.

**Solusi:**
```
Pengirim → [Signal E2EE] → [Tor] → Mailbox onion service
Mailbox → [Punya FCM token penerima dari registrasi awal] → FCM wakeup
Google FCM → Wakeup app penerima (zero content, hanya "ada pesan")
App penerima terjaga → Poll mailbox via Tor → Ambil ciphertext → Decrypt lokal
```

**Trade-off yang jujur:** FCM token penerima harus terdaftar di mailbox saat setup. Mailbox tahu FCM token device penerima (tapi tidak tahu identitas real). Ini satu-satunya titik yang melibatkan Google FCM — isi pesan tidak pernah menyentuh Google.

**Alternatif (v2):** Persistent Tor connection untuk wakeup (lebih private, tapi battery drain lebih tinggi).

---

## 9. Spesifikasi Fitur

### 9.1 Identitas & Onboarding

**ONBOARD-01: Pembuatan Identitas**
- Generate Ed25519 keypair saat pertama buka app (background, < 1 detik)
- Tidak perlu nomor telepon atau email
- User pilih display name (pseudonym boleh)
- Key disimpan di Android Keystore

**ONBOARD-02: Tor Bootstrap Transparan**
- Tor mulai bootstrap di background segera setelah app dibuka
- Layar onboarding (ONBOARD-01 s/d ONBOARD-04) mengisi waktu bootstrap
- User tidak melihat loading bar Tor; melihat progress onboarding yang bermakna
- Jika Tor belum siap saat onboarding selesai: tampilkan animasi "Menyiapkan koneksi aman..." (bukan persentase teknikal)

**ONBOARD-03: Backup Identitas**
- Export identitas sebagai 12-kata seed phrase
- Atau export file terenkripsi passphrase
- Langkah ini sengaja ditempatkan di tengah onboarding untuk mengisi waktu Tor bootstrap
- Tanpa backup, identitas hilang jika app dihapus

**ONBOARD-04: Add Kontak Pertama**
- Tampilkan QR code onion address user
- Ajak scan QR teman, atau salin link: `nexus://add?key=BASE64&name=NAME`
- Langkah ini juga mengisi sisa waktu Tor jika belum selesai

**ONBOARD-05: Tidak Boleh Ada Friction Berikut**
- Konfirmasi email
- Verifikasi nomor telepon
- Captcha
- Terms of service yang blocking (cukup footer kecil)
- Layar loading Tor yang kosong dan membosankan

---

### 9.2 Chat 1-on-1

**CHAT-01: Pesan Teks**
- Format Markdown ringan (bold, italic, inline code)
- Emoji reactions (tap hold → picker)
- Reply quote (swipe kanan → kutipan inline)
- Status: Terkirim ✓ / Diterima ✓✓ / Dibaca ✓✓ biru

**CHAT-02: Media Sharing**
- Gambar (JPEG, PNG, GIF, WebP) hingga 50 MB
- File arbitrary hingga 2 GB
- Chunked transfer 64 KB (warisan desain FT-01 Alter)
- SHA-256 integrity check end-to-end
- Preview inline gambar
- Progress bar; cancel transfer kapan saja

**CHAT-03: Disappearing Messages**
- Timer per-chat: Off / 24 jam / 7 hari / 30 hari
- Sinkron hapus kedua sisi
- Tidak bisa di-recover dari Room DB setelah dihapus

**CHAT-04: Pesan Suara**
- Rekam hingga 5 menit
- Waveform visualizer inline
- Enkripsi sama dengan file

**CHAT-05: Indikator Tor (Minimal)**
- Ikon kecil di header chat yang menunjukkan "koneksi aman aktif" — bukan label "Tor"
- Jika Tor terputus: banner "Koneksi terputus. Mencoba ulang..." tanpa kata "Tor"
- Settings > Advanced: ada toggle verbose untuk tech-savvy user yang ingin tahu detail Tor

---

### 9.3 Grup Chat

**GROUP-01: Pembuatan Grup**
- Hingga 50 anggota (v1)
- Admin pertama = pembuat
- Nama + foto grup opsional

**GROUP-02: Kriptografi Grup (Sender Keys)**
```
Setiap anggota: sender key unik
Pesan: dienkripsi sender key pengirim → didistribusi via Signal session
Anggota baru: tidak bisa baca history (break history)
Anggota keluar: sender key dirotasi → anggota lama tidak bisa baca pesan baru
```

**GROUP-03: Admin Controls**
- Tambah / hapus anggota (+ key rotation otomatis)
- Promote/demote admin
- Link undangan grup (revocable)
- Restrict: siapa yang boleh kirim (semua / admin only)

**GROUP-04: Transport Grup**
- Pesan grup dikirim ke masing-masing mailbox anggota via Tor
- Tidak ada "group server" — tidak ada satu titik yang tahu seluruh anggota grup

---

### 9.4 Onion Mailbox Management

**MAILBOX-01: Mailbox Default**
- Setiap akun punya mailbox onion address yang di-derive dari keypair
- Mailbox default dioperasikan NEXUS, open source
- TTL default: 7 hari

**MAILBOX-02: Self-Host Mailbox**
- Docker image resmi: `nexusapp/mailbox:latest`
- Setup < 5 menit dengan dokumentasi
- User input onion address mailbox di Settings > Advanced

**MAILBOX-03: Mailbox TTL**
- Default: 7 hari — pesan terhapus otomatis dari mailbox
- Konfigurasi oleh user: 1 hari / 7 hari / 30 hari
- Ini bukan history; setelah diterima device, salinan di mailbox dihapus

---

### 9.5 Push Notification

**NOTIF-01: Wakeup via FCM (zero content)**
- FCM hanya kirim sinyal "ada pesan baru" — tanpa isi, tanpa nama pengirim
- App wakeup → pull ciphertext dari mailbox via Tor → decrypt lokal → tampilkan notif

**NOTIF-02: Content Masking**
- Preview notif: "Pesan baru" (bukan nama kontak, bukan isi pesan)
- Bisa diubah ke "Pesan baru dari [Nama]" di Settings (opt-in)

**NOTIF-03: Penanganan Android Battery Optimization**
- Guide user untuk whitelist NEXUS di battery optimizer saat onboarding
- Gunakan foreground service minimal saat mailbox polling aktif

---

## 10. Milestone & Roadmap

### M0 — Fondasi: Crypto + Tor (Minggu 1–5)

```
[ ] Setup project Kotlin + Jetpack Compose + Hilt + Room
[ ] Ed25519 keypair generation + Android Keystore
[ ] SQLCipher database setup
[ ] libsignal-android integration (X3DH + Double Ratchet)
[ ] Tor client integration (pilih: embedded arti-jni atau Orbot API)
[ ] Onion service bootstrap (derive onion address dari keypair)
[ ] Onboarding screen flow (desain untuk Tor bootstrap overlap)
[ ] Unit test crypto: X3DH, Double Ratchet, 1000+ message session
```

**Keputusan desain kritis M0 — Tor client:**

| Opsi | Cara | Pro | Kontra |
|---|---|---|---|
| **Orbot API** | Intent ke Orbot app → pakai proxy SOCKS5 | Ringan, tidak perlu embed Tor | User harus install Orbot terpisah |
| **Embedded arti (JVM)** | Port arti-client Rust ke JVM via JNI | Standalone, tidak perlu Orbot | Binary besar, kompleks build |
| **Tor binary bundled** | Bundle tor binary di APK | Proven (seperti Briar) | Binary besar (~15MB), update manual |

> **Rekomendasi M0:** Mulai dengan **Orbot API** untuk MVP; parallel explore embedded tor binary. Pengguna Alter biasanya sudah punya Orbot. Untuk v1.1: bundle Tor binary seperti Briar.

**Acceptance Criteria M0:**
- AC-M0-01: Keypair generate dan tersimpan di Keystore; tidak bisa diekstrak oleh root
- AC-M0-02: Tor bootstrap berhasil dan onion service aktif (test dengan Orbot)
- AC-M0-03: X3DH key agreement berhasil antara dua device (emulator test)
- AC-M0-04: Double Ratchet encrypt/decrypt roundtrip berhasil; tes 1000+ pesan
- AC-M0-05: Onboarding flow selesai sementara Tor bootstrap berjalan; tidak ada layar tunggu kosong

---

### M1 — Mailbox + Chat 1-on-1 (Minggu 6–12)

```
[ ] Onion Mailbox server (Kotlin/Ktor, diakses via Tor .onion)
[ ] Mailbox client di Android (kirim/terima via Tor)
[ ] Chat screen 1-on-1 (Jetpack Compose)
[ ] Kirim/terima pesan teks
[ ] Status pesan (terkirim, diterima, dibaca)
[ ] Push notification via FCM (wakeup only)
[ ] Contact list screen
[ ] QR code add-contact flow
```

**Acceptance Criteria M1:**
- AC-M1-01: Pesan terkirim saat peer offline; tersampaikan dalam 30 detik setelah peer online
- AC-M1-02: Onboarding dari install → chat pertama: waktu aktif user < 60 detik
- AC-M1-03: Notifikasi muncul di Android 13+ tanpa konten pesan di preview
- AC-M1-04: QR code add-contact: < 30 detik dari buka halaman ke kontak aktif
- AC-M1-05: Tidak ada kata "Tor" di UI yang terlihat user biasa

---

### M2 — Media + File Transfer (Minggu 13–20)

```
[ ] Kirim gambar (JPEG/PNG/GIF/WebP, hingga 50 MB)
[ ] Kirim file arbitrary (hingga 2 GB via chunked transfer)
[ ] Progress bar + cancel
[ ] SHA-256 integrity check
[ ] Preview gambar inline
[ ] Pesan suara (rekam + waveform + play)
```

**Acceptance Criteria M2:**
- AC-M2-01: File 500 MB berhasil terkirim via Tor dengan SHA-256 match
- AC-M2-02: Transfer yang dibatalkan = tidak ada partial file di receiver
- AC-M2-03: Pesan suara 5 menit bisa direkam dan dimainkan inline

---

### M3 — Grup Chat (Minggu 21–28)

```
[ ] Sender Keys implementation
[ ] Create grup (hingga 50 anggota)
[ ] Tambah / hapus anggota + key rotation
[ ] Admin controls
[ ] Link undangan (revocable)
[ ] Notifikasi grup
[ ] Mention @name + reply di grup
```

**Acceptance Criteria M3:**
- AC-M3-01: Anggota keluar → key dirotasi → anggota lama tidak bisa baca pesan baru
- AC-M3-02: Anggota baru tidak bisa baca history sebelum bergabung
- AC-M3-03: Grup 50 anggota: 500 pesan berturutan, 0 hilang, 0 duplikat

---

### M4 — Security Hardening & Polish (Minggu 29–36)

```
[ ] App lock (biometrik / PIN)
[ ] Disappearing messages (per-chat timer)
[ ] Screenshot prevention (FLAG_SECURE)
[ ] Notification content masking
[ ] Panic button (hapus semua data < 2 detik)
[ ] Safety number / QR verify
[ ] Tor embedded binary (tidak perlu Orbot) — atau konfirmasi Orbot required
[ ] Self-host Mailbox: Docker image + dokumentasi
[ ] Open source release
[ ] Audit keamanan eksternal
[ ] Play Store submission
```

**Acceptance Criteria M4:**
- AC-M4-01: Audit eksternal: 0 critical, 0 high yang belum ditutup sebelum release
- AC-M4-02: App lock aktif; tidak bisa dibuka tanpa autentikasi
- AC-M4-03: Panic button hapus semua data dalam < 2 detik (termasuk SQLCipher wipe)
- AC-M4-04: Wireshark capture: tidak ada traffic non-Tor keluar dari device saat app aktif

---

## 11. UX Flow — Layar Kunci

### 11.1 Onboarding dengan Tor Transparan

```
t=0s   ┌─────────────────────┐
       │  [Splash NEXUS]     │  ← Tor bootstrap dimulai silent di background
       │  Logo + tagline     │
       └──────────┬──────────┘
                  │ 3 detik
t=3s   ┌─────────────────────────────────────────────┐
       │  "Selamat datang di NEXUS"                 │
       │  Chat aman tanpa server.                   │
       │                                            │
       │  [Mulai →]                                 │  ← Tor: fetching consensus
       └──────────────────────┬─────────────────────┘
                              │ user tap
t=8s   ┌─────────────────────────────────────────────┐
       │  "Siapa namamu?"                           │
       │  ┌────────────────────────────────┐        │
       │  │ Masukkan nama display...       │        │  ← Tor: building circuits
       │  └────────────────────────────────┘        │
       │  (bisa pseudonym, bisa diubah nanti)       │
       │                                            │
       │  [Lanjut →]                                │
       └──────────────────────┬─────────────────────┘
                              │ ~15 detik pengisian
t=23s  ┌─────────────────────────────────────────────┐
       │  "Simpan identitasmu"                      │
       │  12 kata kunci untuk recovery:             │  ← Tor: biasanya selesai di sini
       │  ┌─────────────────────────────────────┐   │     (30–60 detik normal)
       │  │ kata1 kata2 kata3 kata4 ...          │   │
       │  └─────────────────────────────────────┘   │
       │                                            │
       │  ⚠️ Simpan di tempat aman. Tanpa ini,     │
       │     identitasmu tidak bisa dipulihkan.    │
       │                                            │
       │  [Saya sudah salin →]                      │
       └──────────────────────┬─────────────────────┘
                              │ ~20 detik
t=43s  [Tor siap] ✓

       ┌─────────────────────────────────────────────┐
       │  "NEXUS kamu sudah aktif!"                 │
       │                                            │
       │  [QR Code besar — siap dibagikan]          │
       │                                            │
       │  Bagikan ke temanmu agar mereka bisa       │
       │  menambahkanmu sebagai kontak.             │
       │                                            │
       │  [Selesai →]                               │
       └──────────────────────┬─────────────────────┘
                              │
                    [Chat List — kosong, siap]
```

**Jika Tor belum siap saat onboarding selesai (jaringan lambat):**

```
       ┌─────────────────────────────────────────────┐
       │  [Animasi: lingkaran gradasi berputar]     │  ← bukan "Tor bootstrap 47%"
       │                                            │
       │  "Menyiapkan koneksi aman..."             │
       │  Biasanya butuh <60 detik                 │
       │                                            │
       │  (animasi menarik, bukan loading bar)     │
       └─────────────────────────────────────────────┘
```

### 11.2 Chat Screen

```
┌─────────────────────────────────────────────┐
│ ← Budi          [🔒] [📎] [⋮]              │  ← 🔒 = indikator "koneksi aman"
├─────────────────────────────────────────────┤
│                                             │
│  ┌─────────────────────────────┐            │
│  │ Halo! Gimana kabar?        │  10:21 AM  │
│  └─────────────────────────────┘            │
│                                             │
│              ┌────────────────────────────┐ │
│  10:22 AM ✓✓ │ Baik! Kamu gimana?        │ │
│              └────────────────────────────┘ │
│                                             │
│  Budi sedang mengetik...                   │
├─────────────────────────────────────────────┤
│ [😊] [Tulis pesan...]                 [→]  │
└─────────────────────────────────────────────┘
```

**Catatan UI:**
- `🔒` di header = ikon generik "aman", bukan logo Tor
- Tidak ada label "Tor", "Onion", atau teknikal lainnya di tampilan default
- Settings > Advanced: tampilkan onion address, circuit info, dll. untuk tech-savvy user

---

## 12. Stack Teknologi

### 12.1 Android

| Komponen | Teknologi | Keterangan |
|---|---|---|
| Language | Kotlin 2.x | — |
| UI | Jetpack Compose (latest stable) | — |
| Design System | Material Design 3 | — |
| Async | Kotlin Coroutines + Flow | — |
| DI | Hilt | — |
| Database | Room + SQLCipher | Enkripsi lokal wajib |
| Crypto | libsignal-android | X3DH + Double Ratchet |
| Tor (MVP) | Orbot SOCKS5 proxy | Requires Orbot install |
| Tor (v1.1) | Bundled Tor binary (libtor) | Standalone, tidak perlu Orbot |
| Push | Firebase Cloud Messaging | Wakeup only, zero content |
| Key Storage | Android Keystore System | API 23+ |
| QR Code | ML Kit Barcode + ZXing | — |
| Image | Coil | — |
| Min SDK | Android 8.0 (API 26) | — |
| Target SDK | Android 15 (API 35) | — |

### 12.2 Onion Mailbox Server

| Komponen | Teknologi |
|---|---|
| Language | Kotlin (Ktor) |
| Access | Via Tor (.onion address) — tidak ada clearnet endpoint |
| Storage | SQLite (ciphertext saja) |
| Auth | Ed25519 signature (tidak ada username/password) |
| Deploy | Docker + Tor hidden service config |
| TTL | Configurable; default 7 hari |

### 12.3 Infrastructure

| Service | Catatan |
|---|---|
| Default Mailbox | VPS + Tor hidden service; dioperasikan tim NEXUS |
| Self-host Mailbox | Docker image; user bisa run sendiri |
| FCM | Hanya wakeup signal; Google tidak tahu konten |
| Source code | GitHub public — open source |
| Tidak ada STUN/TURN | Tor menggantikan; tidak perlu NAT traversal |
| Tidak ada WebRTC | Dihapus dari scope; tidak dibutuhkan |

---

## 13. Acceptance Criteria Keseluruhan

### Keamanan

- [ ] **SEC-AC-01** — Wireshark capture: semua traffic dari app adalah Tor (tidak ada cleartext, tidak ada DNS leak)
- [ ] **SEC-AC-02** — Database tidak bisa dibuka tanpa key meski dengan root access
- [ ] **SEC-AC-03** — Key tidak bisa diekstrak dari Android Keystore
- [ ] **SEC-AC-04** — Mailbox tidak bisa mendekripsi pesan yang disimpannya
- [ ] **SEC-AC-05** — Audit eksternal: 0 critical, 0 high yang belum ditutup

### Fungsi

- [ ] **FUNC-AC-01** — Pesan tersampaikan dalam < 3 detik setelah Tor circuit terbentuk (per-session, bukan per-pesan)
- [ ] **FUNC-AC-02** — Offline messaging: pesan dikirim saat penerima offline, tersampaikan dalam < 30 detik setelah online
- [ ] **FUNC-AC-03** — File 500 MB berhasil terkirim via Tor dengan SHA-256 match
- [ ] **FUNC-AC-04** — Grup 50 anggota: 500 pesan, 0 hilang, 0 duplikat

### UX

- [ ] **UX-AC-01** — Onboarding: waktu aktif user < 60 detik (Tor bootstrap tidak masuk hitungan)
- [ ] **UX-AC-02** — Tidak ada kata "Tor", "onion", atau "circuit" yang terlihat oleh user biasa selama onboarding dan chat
- [ ] **UX-AC-03** — Jika Tor gagal connect: pesan error dalam bahasa Indonesia yang human-readable (bukan stack trace atau "Tor error code")

---

## 14. Model Bisnis

### 14.1 Freemium

| Tier | Harga | Fitur |
|---|---|---|
| **Free** | Gratis | Chat 1-on-1, grup hingga 20 anggota, mailbox default, media 50 MB |
| **Premium** | IDR 30.000/bulan | Grup hingga 200 anggota, media 2 GB, custom mailbox, prioritas support |
| **Team** | IDR 150.000/bulan (5 user) | Semua Premium + self-host mailbox support, admin panel |

### 14.2 Yang TIDAK akan dilakukan

- Menjual data pengguna ke pihak manapun
- Iklan berbasis profiling
- Analitik perilaku chat
- Scan konten pesan

---

## 15. Risiko & Mitigasi

| Risiko | Probabilitas | Dampak | Mitigasi |
|---|---|---|---|
| **Network Effect** — susah tumbuh | Tinggi | Tinggi | Onboarding super mudah; share link ke WhatsApp; early access komunitas Alter |
| **Android Doze kill background Tor** | Tinggi | Tinggi | FCM wakeup + whitelist guide di onboarding + foreground service minimal |
| **Orbot tidak terinstall (MVP)** | Sedang | Tinggi | MVP: deteksi Orbot, minta install jika belum ada; v1.1: embed Tor binary |
| **Tor lambat untuk file besar** | Tinggi | Sedang | Komunikasikan di UI: "Transfer besar bisa membutuhkan waktu lebih lama via koneksi aman" |
| **Play Store reject** | Sedang | Tinggi | Review Google Play Developer Policy; comply export control; konsultasi sebelum submit |
| **Mailbox compromise** | Rendah | Sedang | E2EE; mailbox tidak bisa baca isi; self-host opsi |
| **Tor blocked di ISP user (China, Iran, dll.)** | Sedang | Tinggi | v2: Tor bridge/obfs4/Snowflake support (SEC-15) |

---

## 16. Relasi dengan ALTER

| Aspek | ALTER | NEXUS |
|---|---|---|
| Platform | Terminal (TUI) | Android |
| Language | Rust | Kotlin |
| Transport | Tor (arti-client embedded) | Tor (Orbot MVP → embedded v1.1) |
| Crypto | Noise_IK | Signal Double Ratchet |
| Offline messaging | Tidak ada | Onion Mailbox |
| Grup chat | Tidak ada | Sender Keys |
| Target user | Niche tech-savvy | Mainstream + niche |
| Filosofi | **Identik** — Tor sebagai fondasi, bukan pilihan | |

---

## 17. Open Questions

| ID | Pertanyaan | Prioritas |
|---|---|---|
| OQ-01 | Nama final app — "NEXUS" atau pilihan lain? | Tinggi |
| OQ-02 | Tor client MVP: Orbot API (require install Orbot) atau bundled tor binary dari awal? | Tinggi |
| OQ-03 | Mailbox default dioperasikan developer (perlu VPS + Tor HS) atau sepenuhnya self-host dari awal? | Tinggi |
| OQ-04 | Target API minimum: Android 8 (API 26) atau Android 10 (API 29)? | Sedang |
| OQ-05 | Monetisasi: langsung dari launch atau free untuk traction dulu? | Sedang |
| OQ-06 | Bahasa app: Indonesia + English dari awal, atau English-first? | Sedang |
| OQ-07 | Distribusi beta: Google Play (Internal Testing) atau APK direct? | Sedang |

---

## 18. Changelog

**v1.0** — 6 Juli 2026: Dokumen awal PRD NEXUS.
**v1.1** — 6 Juli 2026: Transport disederhanakan ke **Tor-only**. Dihapus: Direct P2P (WebRTC/STUN/TURN), Relay mode, Privacy Spectrum/mode selector. Ditambahkan: desain konkrit Tor bootstrap overlap dengan onboarding, Onion Mailbox sebagai pengganti relay offline messaging, SEC-08 (Tor circuit isolation), keputusan desain Orbot vs embedded Tor. Diperbarui: semua bagian yang mereferensikan multi-mode transport.

---

*Filosofi yang diwarisi dari ALTER: "Privacy is not about having something to hide — it's about having something to protect." — dan Tor bukan pilihan, Tor adalah caranya.*
