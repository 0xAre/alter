//! Semua enum dan struct sederhana yang dipakai di seluruh TUI layer.

use crate::identity::vault;
use crate::identity::pm::PmEntry;
use crate::identity::keypair::KeyBundle;

/// Fase pembuatan vault v3 baru (4-langkah: passphrase ALTER + decoy PM).
#[derive(PartialEq, Eq)]
pub(crate) enum CreatePhase {
    AlterPass,    // Langkah 1: masukkan passphrase ALTER
    AlterConfirm, // Langkah 2: konfirmasi passphrase ALTER
    PmPass,       // Langkah 3: masukkan passphrase PM (decoy)
    PmConfirm,    // Langkah 4: konfirmasi passphrase PM
}

#[derive(PartialEq, Eq)]
pub(crate) enum Screen {
    Splash,
    Unlock,
    /// Argon2id KDF berjalan di background thread — tampilkan spinner
    Unlocking,
    Create,
    /// Registrasi vault baru: 2x Argon2id (slot ALTER + slot PM) + tulis file
    /// berjalan di background thread — tampilkan spinner (sama alasan dengan
    /// `Unlocking`, KDF berat tidak boleh menahan render loop).
    Creating,
    /// Migrasi vault v1/v2 -> v3: sama beban KDF dengan `Creating`, tapi
    /// bundle keypair-nya adalah identitas LAMA (bukan digenerate baru).
    Migrating,
    Init,
    Onboard,
    Main,
    /// M6/v3: mode Password Manager (setiap passphrase membuka PM fungsional)
    PmMain,
    /// M6: form tambah entri PM baru
    PmAdd,
    /// vault lama (v1/v2) terdeteksi → prompt migrasi ke v3 multi-slot
    Migrate,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Browsing,
    AddContact,
    /// UX-01: ganti nama kontak yang dipilih.
    RenameContact,
    InRoom,
    /// FT-01: prompt path file sebelum dikirim.
    SendFile,
}

/// FT-01: state UI transfer file — sisi pengirim maupun penerima.
pub(crate) enum FileTransferUiState {
    None,
    /// Header + byte data file; data sudah dibaca sekali di prepare_file_header
    /// untuk menghindari TOCTOU antara kalkulasi SHA-256 dan pengiriman aktual.
    Prompting(crate::session::file_transfer::FileHeader, Vec<u8>),
    /// FT-AC-02: file > 100 MB menunggu konfirmasi eksplisit [Y/N] sebelum
    /// benar-benar masuk ke `Prompting` (dan terkirim). Bukan hard block —
    /// hanya warning yang menahan sampai user ack.
    ConfirmLarge(crate::session::file_transfer::FileHeader, Vec<u8>),
    Receiving { name: String, total: u64, received: u64 },
    Sending   { name: String, total: u64, sent: u64 },
    /// Transfer selesai + SHA-256 verified. Menunggu pilihan user [S/L/T].
    /// `is_image`: true jika mime=image/* dan ukuran ≤ 10 MB (opsi [L] tersedia).
    Received  { name: String, data: Vec<u8>, is_image: bool },
}

/// UX-06: halaman di dalam room. `Chat` = ruang chat bersama; `Waiting` =
/// halaman 2 "ruang tunggu" netral yang tidak terlihat seperti aplikasi chat
/// (dipakai mis. selagi menunggu balasan). Perpindahan manual via Tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RoomPage {
    Chat,
    Waiting,
}

/// PS (v0.7) / M10: jenis pengamatan presence pasif.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PresenceKind {
    /// Sesi nyata pernah terbuka dengan kontak ini (handshake Noise_IK sukses
    /// = identitas terbukti kriptografis).
    Session,
    /// M10: dial Tor ke onion kontak SUKSES saat kita mencoba connect —
    /// aplikasinya sedang berjalan saat itu (belum tentu dia di room).
    /// Derivat percobaan connect yang memang kita lakukan — BUKAN probe.
    DeviceReachable,
}

/// PS (v0.7): presence pasif per kontak — RAM-only, per-run, TANPA kanal
/// jaringan baru (PS-D01/PS-D04). Data hanya lahir dari koneksi yang
/// benar-benar kita lakukan sendiri. Tidak pernah ditulis ke disk; hilang
/// saat aplikasi ditutup; dibersihkan saat panic-wipe.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PresenceInfo {
    pub kind: PresenceKind,
    /// Tick pengamatan terakhir (run ini).
    pub last_tick: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RoomState {
    None,
    Connecting,
    Handshaking,
    Open,
    PeerLeft,
    Closed,
}

pub(crate) enum Who {
    Me,
    Peer,
    System,
}

pub(crate) struct ChatLine {
    pub who: Who,
    pub text: String,
}

impl ChatLine {
    pub(crate) fn me(text: String) -> Self {
        Self { who: Who::Me, text }
    }
    pub(crate) fn peer(text: String) -> Self {
        Self { who: Who::Peer, text }
    }
    pub(crate) fn system(text: String) -> Self {
        Self { who: Who::System, text }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum NotifLevel {
    Error,
    Warn,
    Success,
    Info,
}

pub(crate) struct Notification {
    pub level: NotifLevel,
    pub text: String,
    pub dismiss_at: Option<u64>,
}

impl Notification {
    pub(crate) fn error(text: impl Into<String>) -> Self {
        Self { level: NotifLevel::Error, text: text.into(), dismiss_at: None }
    }
    pub(crate) fn success(tick: u64, text: impl Into<String>) -> Self {
        Self { level: NotifLevel::Success, text: text.into(), dismiss_at: Some(tick + 30) }
    }
    pub(crate) fn info(tick: u64, text: impl Into<String>) -> Self {
        Self { level: NotifLevel::Info, text: text.into(), dismiss_at: Some(tick + 40) }
    }
}

/// Hasil komputasi KDF+dekripsi dari background thread — semua tipe ini Send.
pub(crate) enum UnlockComputed {
    AlterMode(KeyBundle),
    /// Vault v3 multi-slot: PM (dikenal maupun tak-dikenal) yang persisten di
    /// `slot`. `master` = Argon2 output untuk derive kunci slot saat menyimpan.
    /// Tidak ada varian EmptyPm lagi — setiap passphrase membuka PM fungsional.
    PmMode {
        pm_entries: Vec<PmEntry>,
        master: zeroize::Zeroizing<[u8; 32]>,
        slot: usize,
        vault: Box<[u8; vault::VAULT_V3_SIZE]>,
    },
    NeedsMigration(KeyBundle),
    Err(String),
}

/// Hasil komputasi registrasi vault baru (2x Argon2id + tulis file) dari
/// background thread — bukti bahwa spawn_blocking dipakai, bukan menjalankan
/// KDF langsung di key handler (yang menahan render loop tanpa spinner).
pub(crate) enum CreateComputed {
    // Boxed — hindari clippy::large_enum_variant (KeyBundle jauh lebih besar
    // dari variant Err(String)).
    Ok(Box<KeyBundle>),
    Err(String),
}
