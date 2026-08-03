# PRD: NEXUS — Fusi ALTER × CARAKA (Privacy-Resilient Chat, Untuk Semua Orang)

> **Status dokumen:** Draft v2.0 — menggantikan pendekatan v1.1
> **Tanggal:** 6 Juli 2026
> **Supersedes:** `PRD-nexus-v1.0.md` (v1.0–v1.1) — diarsipkan, bukan dihapus. Alasan supersede ada di §2.
> **Proyek dasar (base codebase):** **CARAKA-APP** (`E:\Project APP\CARAKA-APP`) — bukan proyek Android baru dari nol
> **Warisan kriptografi & filosofi:** **ALTER** v0.5.8 (`E:\Project APP\Alter`)
> **Metodologi dokumen ini:** setiap klaim teknis tentang CARAKA sudah diverifikasi langsung ke source code (bukan hanya ke `PRD.md`/`PROGRESS.md` CARAKA, yang beberapa klaimnya optimis dibanding kode aktual — lihat §2.2). Setiap klaim tentang library Tor Android divalidasi via web search (sumber di §8.3).

---

## 0. Keputusan Kunci — PERLU APPROVAL

Dokumen ini membuat beberapa rekomendasi arsitektur/bisnis yang mengubah arah dari draft v1.1. Ditandai eksplisit di sini agar tidak diam-diam dianggap final — user harus menyetujui sebelum eksekusi.

| # | Keputusan | Rekomendasi dokumen ini | Status |
|---|---|---|---|
| D-01 | **Basis kode**: bangun app baru dari nol (v1.1) vs lanjutkan dari CARAKA-APP | **Lanjutkan dari CARAKA-APP.** ~14k baris Kotlin, mesh transport 5-jalur sudah jalan, Courier Mode sudah terimplementasi penuh (bukan rencana), UI Compose sudah production-grade | ⏳ PERLU APPROVAL |
| D-02 | **Nama produk**: "NEXUS" (identitas baru) vs lanjutkan brand "CARAKA" | **Lanjutkan brand CARAKA** — sudah punya riwayat (hackathon WRECK-IT 7.0), repo `cakra-mesh`, dan nama "Caraka" (=pembawa pesan/kurir) justru makin pas karena Courier Mode adalah fitur nyata. Rebrand ke NEXUS akan membuang ekuitas ini tanpa manfaat teknis. Nama kerja "NEXUS" di dokumen ini dipertahankan hanya sebagai judul file historis | ⏳ PERLU APPROVAL — ini keputusan bisnis/branding, bukan teknis |
| D-03 | **Kripto sesi live (mesh lokal)**: tetap pakai `crypto_box` statis (X25519+XSalsa20-Poly1305, tanpa forward secrecy) vs upgrade ke Noise_IK/Double Ratchet | **Tetap pakai skema existing untuk mesh lokal** (risiko rendah, sudah battle-tested di transport 5-jalur). Forward secrecy penuh (Noise_IK ala ALTER) **hanya ditambahkan untuk jalur baru: Tor/internet**, bukan menggantikan crypto mesh yang sudah jalan | ⏳ PERLU APPROVAL |
| D-04 | **Transport Tor**: Orbot API (proxy eksternal) vs bundle Tor binary (`tor-android`/`kmp-tor`) | **MVP: Orbot API** (paling cepat, risiko rendah). **v1.1: evaluasi bundle** `guardianproject/tor-android` atau `kmp-tor` agar tidak bergantung install app terpisah | ⏳ PERLU APPROVAL |
| D-05 | **Onion Mailbox**: server baru dari nol (v1.1) vs extend abstraksi Courier/Outbox yang sudah ada di CARAKA | **Extend `CourierBundleEntity`/`OutboxEntity` (lane `CARRY`) yang sudah ada** — Onion Mailbox jadi "virtual courier" baru, bukan sistem terpisah | ⏳ PERLU APPROVAL |
| D-06 | **Vault dual-slot deniability (ALTER)**: wajib v1 vs fitur opsional lanjutan | **Fitur opsional/tier lanjut**, bukan syarat rilis awal — kompleksitas UX tinggi untuk pengguna mainstream (sudah jadi kesimpulan riset awal, lihat memori `project-alter-caraka-fusion-validation`) | ⏳ PERLU APPROVAL |
| D-07 | **Positioning**: satu produk untuk semua persona, atau mode/skin terpisah (privacy mainstream vs darurat/BPBD) | **Mode terpisah dalam satu app** — default "Privacy Chat", opsional aktifkan "Mode Darurat/Mesh" — untuk menghindari dilusi pesan pemasaran | ⏳ PERLU APPROVAL |

---

## 1. Ringkasan Eksekutif

Draft v1.1 (`PRD-nexus-v1.0.md`) mengusulkan membangun **NEXUS**, aplikasi Android privacy-chat baru dari nol: Kotlin+Compose, libsignal-android (X3DH+Double Ratchet), Tor-only transport, Onion Mailbox custom. Estimasi 36 minggu (9 bulan) dari kosong.

Setelah audit dua proyek yang sudah ada di workspace ini — **ALTER** (Rust, kripto Noise_IK, Tor, terminal) dan **CARAKA-APP** (Kotlin, mesh Android, sudah production-grade) — ditemukan bahwa **~80% dari scope v1.1 sudah terimplementasi di CARAKA-APP**, termasuk fitur yang v1.1 rencanakan bangun dari nol (Onion Mailbox ~ setara konsep Courier Mode yang SUDAH ADA di kode CARAKA, bukan cuma rencana).

**Perubahan pendekatan v2.0**: bukan "bangun NEXUS dari nol", tapi **"perkuat CARAKA dengan warisan kriptografi & filosofi Tor-first ALTER"**. Hasilnya: produk yang sama ambisiusnya (privacy mainstream + resilient offline mesh + anonymous internet mode), tapi jalur eksekusi dari basis kode yang sudah 80% jadi, bukan dari nol.

**Diferensiator gabungan** (tidak dimiliki satupun kompetitor — Signal, Session, Briar, SimpleX, Element semua asumsikan selalu ada internet):

| Lapisan | Kapabilitas | Sumber |
|---|---|---|
| **Mesh lokal (grid down)** | Wi-Fi Aware/Direct/Nearby/Hotspot Darurat, DTN store-carry-forward, SOS broadcast | ✅ Sudah ada — CARAKA |
| **Internet privat (anonim)** | Tor onion service, tidak ada IP/metadata yang bocor ke siapapun | 🆕 Baru — warisan ALTER |
| **Kurir fisik** | Directed & Stealth/Blind-Drop courier protocol, sudah terimplementasi (`CourierBundleEntity`, `CourierManager`) | ✅ Sudah ada — CARAKA |
| **Kripto kelas atas** | Forward secrecy (Noise_IK-style) untuk jalur Tor; vault deniability opsional | 🆕 Baru — warisan ALTER |

---

## 2. Mengapa Fusi, Bukan Build-From-Scratch

### 2.1 Gap Analysis: Rencana v1.1 vs Realita CARAKA

| Yang v1.1 rencanakan bangun dari nol | Status realita di CARAKA-APP (terverifikasi ke source code) |
|---|---|
| Android native, Jetpack Compose | ✅ Sudah ada — 10 layar, Material 3, ~14k baris Kotlin, build hijau |
| E2EE mobile | ✅ Sudah ada — X25519 + XSalsa20-Poly1305 via Lazysodium `crypto_box` (`CryptoManager.kt`) |
| Identitas kriptografi (bukan nomor telepon) | ✅ Sudah ada — Ed25519 + X25519 keypair, QR identity (`IdentityManager`, `QrIdentityManager`) |
| QR code add-contact | ✅ Sudah ada — `QrIdentityManager` + ZXing, verifikasi tatap muka |
| Onion Mailbox untuk offline delivery (rencana bangun server baru) | ✅ **Setara sudah ada**: `CourierBundleEntity`/`CourierDao`/`CourierManager` — Directed & Stealth mode, lifecycle PENDING_ACCEPT→CARRYING→DELIVERED, **terimplementasi penuh**, bukan sekadar rencana |
| Mode Direct P2P (v1.1 awalnya usul WebRTC, lalu dihapus) | ✅ Sudah ada dan lebih matang — 5 jalur transport mesh (Aware/Direct/Nearby/LAN/Hotspot Darurat) dengan routing BATMAN-style |
| Grup chat dasar | ⚠️ Belum ada eksplisit — perlu dirancang di atas `MeshProtocol` broadcast yang sudah ada |
| Local encrypted storage | ✅ Sudah ada — Room + SQLCipher (AES-256-CBC) |

**Yang v1.1 punya tapi CARAKA belum (kontribusi nyata dari fusi):**

| Kapabilitas | ALTER | Gap di CARAKA (terverifikasi) |
|---|---|---|
| Forward secrecy / session ratcheting | ✅ Noise_IK | ❌ `CryptoManager` CARAKA murni `crypto_box` statis — tidak ada ratcheting/ephemeral session key sama sekali |
| Transport anonim skala internet | ✅ Tor (arti-client) | ❌ CARAKA 100% bergantung jangkauan fisik (Wi-Fi/BT) — nol kapabilitas saat kedua peer tidak dalam radius sama sekali |
| Vault dual-slot deniability | ✅ SEC-15 | ❌ Tidak ada di CARAKA |
| Kunci identitas di secure hardware storage | ✅ mlock + Keystore-equivalent Rust | ⚠️ **CARAKA menyimpan kunci identitas privat di DataStore biasa (plaintext), bukan Android Keystore** — ada TODO eksplisit di kode (`IdentityManager.kt`, baris ~28: `"TODO: Migrate to Android Keystore for production security"`). Ini gap keamanan nyata, bukan cuma dokumentasi usang |
| Rigor security engineering | ✅ 43+ test, fuzzing, audit internal (LAPORAN-AUDIT-KEAMANAN.md) | ❌ CARAKA: **~5 file test total** (bukan ~20% seperti klaim `PROGRESS.md` — realistis 2–5% dari codebase, dan tidak menyentuh crypto/router/outbox/courier sama sekali) |

### 2.2 Catatan Metodologi: Dokumentasi CARAKA vs Kode Aktual

Selama riset untuk dokumen ini, klaim di `PRD.md`/`PROGRESS.md` CARAKA di-cross-check ke source code langsung. Temuan:

- ✅ **Akurat/lebih baik dari ekspektasi**: transport layer (5 kelas: `WifiDirectManager`, `WifiAwareManager`, `NearbyTransport`, `LocalHotspotManager`, `MeshRouter` — semua terimplementasi penuh, bukan stub), Outbox DTN dengan lane `CARRY` terpisah, dan **Courier Mode ternyata benar-benar sudah dikode** (bukan cuma dokumen rencana seperti dugaan awal).
- ⚠️ **Terlalu optimis**: klaim test coverage "~20%" di `PROGRESS.md` — realita ~5 file test, tidak mencakup area kritis (crypto, router, outbox, courier).
- ⚠️ **Gap keamanan nyata**: kunci identitas privat di DataStore plaintext, bukan Keystore — ini konsisten disebutkan sebagai TODO di `PRD.md` §15 CARAKA sendiri, jadi bukan sesuatu yang disembunyikan, tapi perlu jadi prioritas Tier 0 di dokumen gabungan ini (§9).

**Implikasi untuk dokumen ini**: setiap rencana di §11 (Roadmap) mengasumsikan kode CARAKA yang **benar-benar ada**, dievaluasi langsung dari file sumber pada 6 Juli 2026 — bukan dari narasi dokumen CARAKA semata.

---

## 3. Problem Statement (Gabungan)

### 3.1 Masalah Struktural Messaging Mainstream (warisan v1.1)

| Yang Server Tahu | Dampak |
|---|---|
| Siapa bicara dengan siapa (metadata sosial graph) | Bisa dipeta jaringan sosial pengguna |
| Kapan dan seberapa sering | Traffic pattern = behavioral profiling |
| Nomor telepon / email | Identitas nyata terhubung ke akun |
| Server bisa dipaksa otoritas hukum | Data historis bisa diminta kapanpun |

### 3.2 Masalah Konektivitas Terputus (warisan CARAKA)

Semua aplikasi di atas — termasuk Signal, Session, dan v1.1 NEXUS asli — **berasumsi selalu ada jalur internet**. Saat infrastruktur pusat (BTS, internet, listrik) tumbang akibat bencana atau serangan siber, semuanya mati total. Ini bukan skenario hipotetis di Indonesia — ini konteks asal CARAKA (WRECK-IT 7.0, track *Cyber Warfare: Silent War on The Fifth Domain*).

### 3.3 Masalah App Privacy Existing

| Pain Point | Contoh Konkret |
|---|---|
| UX teknikal dan intimidatif | Briar: harus paham apa itu Tor |
| Tidak ada offline messaging tanpa internet sama sekali | Semua privacy app (termasuk Session, SimpleX) tetap butuh internet; tidak ada yang punya mesh lokal asli |
| Tidak ada grup chat layak | Jami, Briar: grup unstable |
| Terlihat seperti "app hacker" | Stigma mencegah adopsi mainstream |

### 3.4 Gap yang Belum Diisi Siapapun

> Tidak ada aplikasi chat yang menutup **ketiga** lapisan sekaligus: (1) privasi dari surveillance korporat/negara saat online, (2) tetap berfungsi saat *tidak ada internet sama sekali*, dan (3) UX yang tidak mengintimidasi pengguna awam.

CARAKA mengisi (2) dengan sangat baik. ALTER mengisi (1) dengan sangat baik. Tidak satupun mengisi ketiganya sendirian. Ini alasan inti fusi.

---

## 4. Tujuan Produk

### 4.1 Goals

1. **Pertahankan seluruh kapabilitas mesh CARAKA yang sudah battle-tested** — jangan regresi fitur yang sudah jalan (F1–F20 di PRD CARAKA)
2. **Tambahkan lapisan internet privat via Tor** — transport baru sejajar dengan 5 transport mesh yang sudah ada, bukan pengganti
3. **Tutup gap keamanan nyata di CARAKA**: migrasi kunci identitas ke Android Keystore, naikkan test coverage area kritis (crypto/router/outbox/courier)
4. **Forward secrecy untuk jalur Tor/internet** (Noise_IK-style, warisan ALTER) — tanpa mengubah crypto mesh lokal yang sudah stabil
5. **Onboarding <60 detik aktif user** — pola overlap dengan bootstrap Tor (warisan desain v1.1, §10.1)
6. **Positioning ganda tanpa dilusi pesan** — mode "Privacy Chat" default vs mode "Darurat/Mesh" opsional (D-07)
7. **Open source, self-auditable** — kode publik, LICENSE dideklarasikan (menutup gap yang sudah diketahui CARAKA)

### 4.2 Non-Goals (v1 — sengaja tidak dikerjakan)

| Item | Alasan |
|---|---|
| iOS app | Fokus Android dulu, selaras dengan CARAKA |
| Voice / video call | Tor & mesh latency tidak cocok untuk real-time |
| Rewrite crypto mesh lokal ke Noise_IK/Double Ratchet | Risiko regresi tinggi pada sistem yang sudah battle-tested; forward secrecy penuh cukup di jalur Tor dulu (D-03) |
| Vault dual-slot deniability sebagai fitur wajib | Kompleksitas UX terlalu tinggi untuk mainstream di v1 (D-06) |
| Multi-device sync | Kompleks di arsitektur P2P/mesh manapun; defer v2 |
| Mode "matikan enkripsi" / degradasi keamanan | Bertentangan dengan prinsip fail-closed kedua proyek asal |

---

## 5. Target Pengguna & Positioning

### 5.1 Dua Mode, Satu Aplikasi (D-07)

```
CARAKA (app tunggal)
│
├── Mode default: "Privacy Chat"
│     Target: mainstream privacy-conscious, ex-pengguna Alter, aktivis/jurnalis
│     Transport terlihat: Internet (Tor, invisible) + mesh lokal otomatis sbg fallback
│
└── Mode opsional: "Darurat / Mesh" (bisa diaktifkan manual atau auto saat internet hilang)
      Target: responder bencana (BPBD/Polri/PMI), relawan, warga terdampak
      Fitur: SOS broadcast, Hotspot Darurat, visualisasi jaringan, role otoritas
```

### 5.2 Persona

**Persona A — "Si Pengguna Alter/Privacy-Conscious"** (warisan v1.1)
Ingin chat aman dari Meta/Google, tidak mau belajar kriptografi, butuh onboarding mudah untuk mengajak orang awam.

**Persona B — "Si Aktivis/Jurnalis"** (warisan v1.1)
Butuh anonimitas kelas Tor, IP tidak boleh bocor, offline messaging saat sumber tidak online.

**Persona C — "Responder Bencana"** (warisan CARAKA, PRD CARAKA §3)
BPBD/Polri/PMI/relawan — butuh koordinasi saat internet/BTS mati, SOS broadcast, visualisasi node lapangan.

**Persona D — "Warga Terdampak Bencana"** (warisan CARAKA)
Minta bantuan tanpa sinyal, hanya butuh SOS + chat dasar dengan node terdekat.

---

## 6. Model Ancaman (Threat Model Gabungan)

### 6.1 Adversary Model per Lapisan Transport

| Adversary | Terhadap Mesh Lokal (existing CARAKA) | Terhadap Tor/Internet (baru) |
|---|---|---|
| ISP / network monitoring | Tidak relevan (tidak lewat ISP) | ✅ Tor menyembunyikan traffic |
| Corporate surveillance (Meta/Google) | ✅ Tidak ada server korporat terlibat | ✅ Sama |
| Physical device seizure | ✅ SQLCipher — **tapi kunci identitas privat saat ini TIDAK terlindungi Keystore (gap nyata, lihat §2.2)** | Sama, plus onion key |
| Network-level IP correlation | N/A (tidak ada IP publik di mesh lokal) | ✅ Tor hides IP |
| Adversary lokal fisik (sniff Wi-Fi Direct/Aware) | ⚠️ Payload terenkripsi E2E, tapi metadata routing (peerId, hop) terlihat di `MeshProtocol` JSON | N/A |
| Forge/hoax message | ✅ Ed25519 signature + FLAG protocol (konsensus ≥3) | Sama |

### 6.2 Yang Tidak Dilindungi (Jujur — warisan kedua PRD asal)

- ❌ Device compromise (malware/keylogger)
- ❌ SOS broadcast **sengaja tidak dienkripsi** (agar semua node bisa membaca) — hanya ditandatangani. Ini **keputusan desain locked CARAKA**, jangan diubah tanpa approval eksplisit (mengorbankan life-safety readability demi confidentiality tidak masuk akal untuk kasus darurat)
- ❌ Traffic correlation attack di Tor (batas Tor itu sendiri)
- ⚠️ Forward secrecy **belum ada** di jalur mesh lokal (crypto statis) — diterima sebagai trade-off v1 (D-03), sesi mesh bersifat langsung/real-time sehingga eksposur lebih rendah dibanding pesan tersimpan lama

---

## 7. Prinsip Desain

1. **Jangan regresi apa yang sudah battle-tested** — mesh transport, DTN, Courier Mode CARAKA adalah aset, bukan kode yang perlu ditulis ulang
2. **Tor sebagai lapisan tambahan, bukan pengganti** — beda dengan v1.1 yang "Tor-only", di sini Tor melengkapi mesh untuk skenario di luar jangkauan fisik
3. **Invisible security** (warisan v1.1) — Tor bootstrap transparan, bahasa UI human-readable, bukan istilah teknikal
4. **Fail-closed, bukan fail-silent** (warisan kedua proyek) — kegagalan transport diberi tahu jujur, tidak diam-diam turun ke mode kurang aman
5. **Extend, jangan duplikasi** — Onion Mailbox = perluasan `OutboxEntity`/`CourierBundleEntity` yang sudah ada, bukan sistem baru terpisah (D-05)
6. **Mode terpisah untuk persona berbeda** (D-07) — hindari UI yang membingungkan karena mencoba melayani semua orang sekaligus

---

## 8. Arsitektur Teknis Gabungan

### 8.1 Gambaran Besar

```
┌──────────────────────────────────────────────────────────────────────┐
│                         CARAKA Android App                          │
│                                                                      │
│  ┌──────────────┐  ┌───────────────────────┐  ┌──────────────────┐ │
│  │  Jetpack     │  │   CryptoManager        │  │  Room + SQLCipher│ │
│  │  Compose UI  │  │   (existing: X25519+   │  │  (existing)      │ │
│  │  (existing)  │  │   XSalsa20-Poly1305)   │  │                  │ │
│  │              │  │   + Noise_IK layer 🆕  │  │                  │ │
│  │              │  │   (khusus jalur Tor)   │  │                  │ │
│  └──────────────┘  └───────────────────────┘  └──────────────────┘ │
│                                                                      │
│  ┌──────────────────────────────────────────────────────────────┐  │
│  │        MeshManager (facade — existing, extend saja)          │  │
│  │                                                                │  │
│  │  ┌──────────┐ ┌──────────┐ ┌─────────┐ ┌─────────┐ ┌───────┐ │  │
│  │  │WifiAware │ │WifiDirect│ │ Nearby  │ │Hotspot  │ │ Tor   │ │  │
│  │  │(existing)│ │(existing)│ │(existing│ │Darurat  │ │Transp.│ │  │
│  │  │          │ │= brain   │ │)        │ │(existing│ │ 🆕    │ │  │
│  │  └──────────┘ └──────────┘ └─────────┘ └─────────┘ └───────┘ │  │
│  └──────────────────────────────────────────────────────────────┘  │
│                                                                      │
│  ┌──────────────────────────────────────────────────────────────┐  │
│  │  MeshRepository / MeshRouter / Outbox (DTN) — existing        │  │
│  │  CourierBundleEntity/CourierManager — existing, extend utk    │  │
│  │  Onion Mailbox sebagai "virtual carrier" 🆕                   │  │
│  └──────────────────────────────────────────────────────────────┘  │
└──────────────────────────────────────────────────────────────────────┘
```

**Prinsip integrasi**: `TorTransport` baru diimplementasikan sebagai transport ke-6 yang mengikuti interface `MeshTransport` yang sama seperti `WifiDirectManager`/`WifiAwareManager` — pola arsitektur existing CARAKA sudah dirancang untuk multi-transport (`MeshManager` adalah facade yang memasang overlay sink per transport), jadi menambah Tor **tidak memerlukan refactor besar**, hanya modul baru yang mengikuti kontrak yang sama.

### 8.2 Kripto: Dua Jalur, Konsisten dengan Konteksnya

```
Mesh lokal (existing, TIDAK diubah):
  X25519 (static) + XSalsa20-Poly1305 (crypto_box) + Ed25519 signature
  → cocok untuk sesi langsung/real-time, risiko rendah (kontak fisik/QR verified)

Tor/Internet (BARU, warisan ALTER):
  Noise_IK (X25519 ephemeral + ChaCha20Poly1305 + BLAKE2s) → forward secrecy per-sesi
  → dipakai HANYA untuk pesan yang melalui Tor, termasuk pesan tersimpan di
    Onion Mailbox (§8.3) yang berpotensi disimpan lebih lama → forward secrecy lebih penting
```

**Catatan implementasi**: Noise_IK ALTER ditulis di Rust (`snow` crate). Untuk CARAKA (Kotlin), opsi implementasi:
- **(a)** Reimplementasi handshake Noise_IK murni di Kotlin memakai primitif yang CARAKA sudah punya via Lazysodium (X25519, ChaCha20Poly1305 tersedia di libsodium) — tidak perlu bridging Rust
- **(b)** Bridge JNI/UniFFI ke crate `snow` yang sudah dipakai ALTER — reuse kode teraudit, tapi kompleksitas build lintas-bahasa lebih tinggi

Rekomendasi: mulai dengan (a) untuk MVP, evaluasi (b) jika audit eksternal menuntut reuse implementasi yang sudah teraudit. **Ini keputusan teknis yang perlu divalidasi lebih lanjut sebelum M1 (lihat OQ-03).**

### 8.3 Transport Tor — Opsi Implementasi (Divalidasi via Web Search)

| Opsi | Cara kerja | Pro | Kontra |
|---|---|---|---|
| **Orbot API** (`guardianproject/orbot-android`) | Intent ke app Orbot terpisah → proxy SOCKS5 | Paling cepat diimplementasi, dipakai luas app privacy Android lain | User harus install Orbot terpisah |
| **tor-android** (`guardianproject/tor-android`) | Bundle Tor binary + `TorService` langsung di APK | Standalone, tidak perlu app terpisah, dirancang mengikuti Android lifecycle | Ukuran APK bertambah, kompleksitas build native lebih tinggi |
| **kmp-tor** (`05nelsonm/kmp-tor`) | Library Kotlin Multiplatform untuk embed Tor | Native Kotlin API, tidak perlu JNI manual dari app-side | Library relatif baru, perlu evaluasi kematangan/maintenance sebelum dipakai produksi |

**Rekomendasi (D-04)**: MVP pakai **Orbot API** (risiko implementasi terendah, sesuai rekomendasi asli v1.1 M0). Evaluasi migrasi ke `tor-android` atau `kmp-tor` di v1.1 setelah MVP tervalidasi, agar pengguna tidak perlu install aplikasi terpisah.

*Sumber: [guardianproject/tor-android](https://github.com/guardianproject/tor-android), [guardianproject/orbot-android](https://github.com/guardianproject/orbot-android), [05nelsonm/kmp-tor](https://github.com/05nelsonm/kmp-tor), [TorService — Guardian Project](https://guardianproject.info/code/tor-android/) — divalidasi 6 Juli 2026.*

### 8.4 Onion Mailbox = Perluasan Courier Mode yang Sudah Ada

CARAKA sudah punya abstraksi tepat untuk ini — **jangan bangun sistem baru** (D-05):

```
Courier Mode existing (fisik):
  A → enkripsi untuk Z → titip ke B (manusia, kurir buta) → B temu Z → Z decrypt
  Tabel: courier_bundle (CourierBundleEntity), state: PENDING_ACCEPT→CARRYING→DELIVERED

Onion Mailbox (BARU — pola yang SAMA, carrier-nya bukan manusia tapi onion service):
  A → enkripsi untuk Z (Noise_IK, §8.2) → kirim ke Mailbox.onion Z (via Tor) →
  Mailbox simpan ciphertext → Z online → poll via Tor → decrypt

  Implementasi: reuse CourierBundleEntity dengan carrier type baru "ONION_MAILBOX"
  alih-alih "HUMAN" — lifecycle state machine yang sama, DAO yang sama, hanya
  transport pengantar (§8.1 TorTransport) dan target penyimpanan yang berbeda.
```

Ini bukan cuma penghematan effort — secara konseptual **lebih koheren**: CARAKA sudah punya model "pembawa pesan yang tidak bisa membaca isi" (kurir buta). Onion Mailbox adalah instansiasi digital dari model yang sama.

---

## 9. Spesifikasi Keamanan

### Tier 0 — Wajib sebelum status "commercial-ready" (gate rilis)

| ID | Fitur | Justifikasi | Status saat ini |
|---|---|---|---|
| SEC-01 | **Migrasi kunci identitas ke Android Keystore** | Menutup gap nyata: saat ini plaintext di DataStore (`IdentityManager.kt` TODO) | 🔴 Belum — prioritas tertinggi |
| SEC-02 | Tor transport untuk jalur internet (opsional per-kontak) | Mengisi gap CARAKA: nol kapabilitas di luar jangkauan fisik | 🆕 Baru |
| SEC-03 | Noise_IK forward secrecy untuk pesan via Tor/Mailbox | Pesan tersimpan lama di mailbox butuh proteksi lebih dari crypto statis | 🆕 Baru |
| SEC-04 | LICENSE file dideklarasikan | Prasyarat legal untuk rilis komersial/open source | 🔴 Belum ada sama sekali |
| SEC-05 | Test coverage area kritis: crypto, router, outbox, courier | Realita saat ini ~5 file test, nol coverage di area ini — tidak boleh rilis komersial dengan kondisi ini | 🔴 ~2-5%, jauh dari cukup |
| SEC-06 | Key pinning kontak (perubahan key = peringatan eksplisit) | Cegah MITM | ⚠️ Perlu verifikasi — belum dikonfirmasi ada di kode |
| SEC-07 | Onion address / Tor circuit isolation per-kontak | Cegah korelasi traffic antar percakapan | 🆕 Baru |

### Tier 1 — High priority, v1

| ID | Fitur | Justifikasi |
|---|---|---|
| SEC-08 | Field-test multi-device (≥3 device fisik) | Sudah jadi item pending CARAKA (`PROGRESS.md`) — gate wajib sebelum klaim "mesh berfungsi" secara komersial |
| SEC-09 | App lock (biometrik/PIN) | Perlindungan akses fisik |
| SEC-10 | Notification content masking | Preview notif tidak tampilkan isi pesan |
| SEC-11 | Disappearing messages (timer) | Untuk mode "Privacy Chat" |
| SEC-12 | PKI/atestasi otoritas nyata (ganti seed demo `GARUDA_MESH_AUTHORITY_*`) | Item known-gap CARAKA — wajib sebelum dipakai institusi (BPBD/Polri) sungguhan |

### Tier 2 — Opsional/lanjutan (bukan syarat v1)

| ID | Fitur | Justifikasi |
|---|---|---|
| SEC-13 | Vault dual-slot deniability (warisan ALTER SEC-15) | Kompleksitas UX tinggi; fitur "wow" untuk power user, bukan kebutuhan mainstream (D-06) |
| SEC-14 | Tor traffic obfuscation (obfs4/Snowflake, warisan ALTER SEC-06) | Bypass DPI; hanya relevan untuk pengguna di negara sensor Tor |
| SEC-15 | Sealed sender di Onion Mailbox | Mailbox tidak tahu siapa pengirim, hanya siapa penerima |

**Catatan eksplisit soal SOS (locked, jangan ubah tanpa approval)**: SOS broadcast CARAKA **sengaja tidak dienkripsi** — hanya ditandatangani Ed25519 — agar semua node bisa membaca pesan darurat. Ini keputusan desain yang benar untuk konteks life-safety dan **tidak termasuk dalam scope perubahan** dokumen ini.

---

## 10. Spesifikasi Fitur (Ringkas — Delta dari CARAKA Existing)

### 10.1 Onboarding

- **Reuse** `ProfileSetup` screen CARAKA yang sudah ada
- **Tambahkan**: overlap Tor bootstrap di background selama onboarding berjalan (pola dari v1.1 — lihat draft lama untuk desain timeline detail t=0s sampai t=43s, masih relevan dan bisa dipakai langsung)
- Bahasa UI tetap human-readable ("Menyiapkan koneksi aman..." bukan "Tor bootstrap 47%")

### 10.2 Chat 1-on-1

- Semua fitur existing CARAKA (`sendDirectMessage`, status delivery, dsb.) dipertahankan
- **Tambahan**: indikator transport aktif per kontak (Mesh Lokal / Internet Privat) — minimal, ikon generik, bukan istilah teknikal "Tor"

### 10.3 Onion Mailbox (Delivery Saat Offline via Internet)

- Lihat §8.4 — extend `CourierBundleEntity` dengan carrier type `ONION_MAILBOX`
- TTL default mengikuti pola `MeshPolicy` existing (bukan re-invent parameter baru)

### 10.4 Grup Chat

- **Belum ada di CARAKA** — perlu dirancang baru di atas `MeshProtocol` broadcast yang sudah ada
- Rekomendasi: mulai dari model broadcast-to-known-peers (tanpa Sender Keys kompleks dulu) untuk v1, evaluasi Sender Keys formal untuk v2 jika grup >20 anggota dibutuhkan

### 10.5 Mode Darurat/Mesh (Toggle Eksplisit, D-07)

- Semua fitur CARAKA existing (SOS 4 kategori, Hotspot Darurat, visualisasi jaringan, role otoritas) tetap ada, dikelompokkan sebagai mode terpisah agar tidak membingungkan pengguna mode "Privacy Chat" default

---

## 11. Milestone & Roadmap (Revisi Total — Basis Sudah Ada)

Berbeda dari v1.1 (36 minggu dari nol), roadmap ini dimulai dari kode yang sudah berjalan. Estimasi minggu bersifat kasar dan **perlu divalidasi tim engineering** — bukan komitmen final.

### Fase 0 — Hardening Dasar (Minggu 1–4): tidak ada fitur baru, tutup gap yang sudah diketahui

```
[ ] SEC-01: migrasi kunci identitas ke Android Keystore
[ ] SEC-04: tambahkan LICENSE
[ ] SEC-05: test coverage untuk CryptoManager, MeshRouter, OutboxDao, CourierManager
[ ] SEC-08: eksekusi field-test ≥3 device fisik (checklist sudah ada di
    docs/implementation/device-test-session-2026-06-14.md CARAKA — tinggal jalankan)
```

**Acceptance Criteria Fase 0:**
- AC-F0-01: kunci identitas tidak bisa diekstrak tanpa root; Keystore-backed
- AC-F0-02: crypto/router/outbox/courier punya test coverage >70% masing-masing
- AC-F0-03: field test 3+ device: unicast offline→online, carry via kurir, SOS multi-hop — semua lolos checklist existing

### Fase 1 — Tor Transport (Minggu 5–10)

```
[ ] Integrasi Orbot API (D-04) sebagai TorTransport baru mengikuti interface MeshTransport
[ ] Onion service per-device (identitas Tor terhubung ke keypair existing)
[ ] Deteksi Orbot, prompt install jika belum ada
[ ] UI: onboarding overlap bootstrap Tor (§10.1)
```

**Acceptance Criteria Fase 1:**
- AC-F1-01: dua device tanpa jangkauan mesh sama sekali bisa chat via Tor
- AC-F1-02: onboarding aktif user <60 detik; Tor bootstrap tidak menghalangi

### Fase 2 — Crypto Uplift untuk Jalur Tor (Minggu 11–16)

```
[ ] Implementasi Noise_IK di Kotlin (opsi (a) §8.2) untuk sesi via Tor
[ ] Unit test forward secrecy: 1000+ pesan, key rotation per sesi
[ ] Tidak menyentuh crypto mesh lokal (no regression)
```

**Acceptance Criteria Fase 2:**
- AC-F2-01: sesi Tor punya forward secrecy terverifikasi (kompromi kunci sesi tidak bongkar histori)
- AC-F2-02: mesh lokal tidak ada regresi (semua test existing tetap lolos)

### Fase 3 — Onion Mailbox (Minggu 17–22)

```
[ ] Extend CourierBundleEntity dengan carrier type ONION_MAILBOX (§8.4)
[ ] Mailbox server minimal (Ktor, diakses via .onion, tidak ada clearnet endpoint)
[ ] Offline delivery end-to-end test
```

**Acceptance Criteria Fase 3:**
- AC-F3-01: pesan terkirim saat peer offline (internet), tersampaikan <30 detik setelah online
- AC-F3-02: mailbox tidak bisa mendekripsi payload yang disimpannya

### Fase 4 — Grup Chat & Mode Darurat Terpisah (Minggu 23–28)

```
[ ] Grup chat dasar di atas broadcast existing
[ ] UI toggle Mode Darurat/Mesh terpisah dari Mode Privacy Chat (D-07)
```

### Fase 5 — Polish, Audit, Rilis (Minggu 29–34)

```
[ ] Vault deniability opsional (jika di-approve, D-06)
[ ] Audit keamanan eksternal
[ ] Play Store submission
```

**Estimasi total: ~34 minggu** (vs 36 minggu di v1.1) — **namun** dengan cakupan fitur jauh lebih luas (mesh + Tor + courier, bukan cuma Tor) karena ~34 minggu di sini termasuk hardening basis existing, bukan membangun basis dari nol. Perbandingan apple-to-apple: fitur setara "chat 1-on-1 + offline messaging + QR contact" yang jadi scope MVP v1.1 (M0–M1, 12 minggu) sudah **selesai** di CARAKA hari ini.

---

## 12. Stack Teknologi

### 12.1 Android (existing CARAKA + tambahan)

| Komponen | Teknologi | Status |
|---|---|---|
| Language | Kotlin 2.0.21 | ✅ Existing |
| UI | Jetpack Compose + Material 3 | ✅ Existing |
| DI | Manual (`CarakaApp`) | ✅ Existing — tidak diubah ke Hilt tanpa alasan kuat |
| Database | Room 2.6.1 + SQLCipher 4.5.4 | ✅ Existing |
| Crypto (mesh) | Lazysodium 5.1.0 (X25519, XSalsa20-Poly1305, Ed25519, BLAKE2b) | ✅ Existing |
| Crypto (Tor, baru) | Noise_IK via Lazysodium primitives (X25519+ChaCha20Poly1305) | 🆕 Baru |
| Transport mesh | Wi-Fi Aware, Wi-Fi Direct, Nearby Connections 19.3.0, LAN, Hotspot Darurat | ✅ Existing |
| Transport internet | Orbot API (MVP) → evaluasi `tor-android`/`kmp-tor` (v1.1) | 🆕 Baru |
| Identity/QR | ZXing 4.3.0 | ✅ Existing |
| Key storage | Android Keystore (migrasi dari DataStore) | 🔴 Perlu dikerjakan |
| Min SDK | 26 | ✅ Existing |

### 12.2 Mailbox Server (Baru, Minimal)

| Komponen | Teknologi |
|---|---|
| Language | Kotlin (Ktor) — konsisten dengan preferensi ALTER draft v1.1 |
| Access | Hanya via Tor .onion — tidak ada clearnet endpoint |
| Storage | SQLite (ciphertext saja) |

---

## 13. Model Bisnis

### 13.1 Dua Jalur Monetisasi (Selaras dengan D-07 Dual-Mode)

**Consumer (Mode Privacy Chat):**

| Tier | Harga | Fitur |
|---|---|---|
| Free | Gratis | Chat 1-on-1, mesh lokal, mailbox default, media dasar |
| Premium | IDR 30.000/bulan | Grup lebih besar, custom mailbox, media lebih besar |

**Institusi (Mode Darurat/Mesh):**

| Tier | Model | Fitur |
|---|---|---|
| BPBD/Pemda/NGO | Lisensi/kontrak | PKI otoritas produksi (ganti seed demo), dashboard koordinasi, dukungan deployment |

Ini memanfaatkan konteks asal CARAKA (dirancang untuk responder bencana) sebagai jalur B2G/B2B yang tidak ada di draft v1.1 sama sekali — potensi model bisnis tambahan yang lebih defensible daripada consumer freemium semata.

### 13.2 Yang Tidak Akan Dilakukan

- Menjual data pengguna
- Iklan berbasis profiling
- Scan konten pesan

---

## 14. Risiko & Mitigasi

| Risiko | Probabilitas | Dampak | Mitigasi |
|---|---|---|---|
| **Dilusi positioning** — dua persona sangat berbeda dalam satu app | Sedang | Tinggi | Mode terpisah eksplisit (D-07), bukan satu UI untuk semua |
| **Kompleksitas maintain dua skema kripto** (statis untuk mesh, Noise_IK untuk Tor) | Sedang | Sedang | Batasi scope Noise_IK hanya ke jalur Tor; dokumentasikan batas tegas di kode |
| **Test coverage rendah saat ini** jadi utang teknis yang menumpuk saat fitur baru ditambah | Tinggi jika diabaikan | Tinggi | Fase 0 eksplisit sebagai gate sebelum fitur baru (§11) |
| **Orbot tidak terinstall (MVP Tor)** | Sedang | Tinggi | Deteksi + prompt install; evaluasi bundle Tor di v1.1 |
| **Android Doze membunuh background** (baik mesh maupun Tor polling) | Tinggi | Tinggi | CARAKA sudah punya `MeshForegroundService` + duty cycling — extend pola yang sama untuk Tor polling, jangan bikin mekanisme terpisah |
| **Network Effect** | Tinggi | Tinggi | Mode Darurat/Institusi sebagai jalur adopsi awal yang tidak bergantung network effect konsumer (beda dengan chat app biasa) |
| **Play Store policy soal enkripsi/anonimitas** | Sedang | Tinggi | Review kebijakan sebelum submit; konsultasi hukum ekspor kripto |

---

## 15. Silsilah: ALTER — CARAKA — Produk Gabungan

| Aspek | ALTER | CARAKA | Produk Gabungan (dok ini) |
|---|---|---|---|
| Platform | Terminal (TUI) | Android | Android |
| Bahasa | Rust | Kotlin | Kotlin (basis CARAKA) |
| Transport | Tor (arti-client) + LAN | Wi-Fi Aware/Direct/Nearby/Hotspot | **Keduanya**: mesh existing + Tor baru |
| Crypto | Noise_IK (forward secrecy) | X25519+XSalsa20-Poly1305 (statis) | Statis untuk mesh, Noise_IK untuk Tor |
| Offline messaging | Tidak ada (room-bound sync) | DTN store-carry-forward + Courier Mode | Diperluas: + Onion Mailbox (varian courier digital) |
| Grup chat | Tidak ada | Tidak ada (broadcast SOS saja) | Baru dirancang, v1 sederhana |
| Rigor security | 43+ test, fuzzing, audit internal | ~5 test, belum diaudit | Target: naikkan CARAKA ke standar setara ALTER (Fase 0) |
| Target user | Niche tech-savvy | Responder bencana + relawan | Mainstream privacy + niche darurat (dua mode) |
| Filosofi | Tor sebagai fondasi, bukan pilihan | Ketahanan tanpa infrastruktur pusat | **Gabungan**: ketahanan penuh — online privat (Tor) DAN offline total (mesh) |

---

## 16. Open Questions

| ID | Pertanyaan | Prioritas |
|---|---|---|
| OQ-01 | Nama final produk — lanjut "CARAKA" (rekomendasi, D-02) atau rebrand? | Tinggi |
| OQ-02 | Repo mana yang jadi source of truth setelah fusi — `cakra-mesh` (CARAKA existing) diperluas, atau repo baru? | Tinggi |
| OQ-03 | Noise_IK di Kotlin: reimplementasi murni vs bridge JNI ke crate `snow` ALTER (§8.2)? | Tinggi |
| OQ-04 | Siapa yang mengoperasikan Mailbox default (perlu VPS + Tor HS) — tim yang sama dengan yang maintain CARAKA? | Sedang |
| OQ-05 | Target institusi (BPBD dsb.) — sudah ada kontak/pilot nyata, atau masih hipotesis pasar? | Sedang |
| OQ-06 | Timeline Fase 0 (hardening) — apakah 4 minggu realistis dengan kapasitas tim saat ini? | Sedang |
| OQ-07 | Apakah tim yang sama mengerjakan kedua basis kode (Rust ALTER + Kotlin CARAKA), atau perlu SDM tambahan yang paham Kotlin/Android? | Tinggi |

---

## 17. Changelog

**v1.0 → v1.1** (dokumen lama, `PRD-nexus-v1.0.md`): Transport disederhanakan ke Tor-only; dihapus Direct P2P/WebRTC/Privacy Spectrum.

**v1.1 → v2.0** (dokumen ini, 6 Juli 2026): **Perubahan pendekatan fundamental** — dari "bangun NEXUS dari nol" menjadi "perkuat CARAKA-APP dengan warisan kripto & filosofi Tor-first ALTER". Ditambahkan: gap analysis terverifikasi source code (§2), 7 keputusan PERLU APPROVAL (§0), arsitektur integrasi Tor sebagai transport ke-6 di `MeshManager` existing (§8), Onion Mailbox sebagai perluasan Courier Mode yang sudah terimplementasi (§8.4, bukan sistem baru), roadmap direvisi total berbasis kode existing (§11), model bisnis dual consumer+institusi (§13). Dihapus dari assumsi v1.1: bahwa app harus dibangun dari nol dengan libsignal-android.

---

*Filosofi yang diwarisi dari ALTER: "Privacy is not about having something to hide — it's about having something to protect." Filosofi yang diwarisi dari CARAKA: "When The Grid Falls, We Rise." Digabung: ketahanan komunikasi tidak boleh bergantung pada satu titik kegagalan — baik itu server korporat, maupun infrastruktur pusat yang bisa tumbang.*
