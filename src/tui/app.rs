//! App struct + impl — state utama TUI.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::mpsc;

use crate::contacts::{self, Contact};
use crate::identity::keypair::KeyBundle;
use crate::identity::pm::PmEntry;
use crate::identity::vault;
use crate::platform;
use crate::transport::LanMode;
use crate::transport::obfs4::Obfs4Status;
use crate::transport::tor::{BootstrappedTor, TorContext};

use super::types::{
    ChatLine, CreateComputed, CreatePhase, FileTransferUiState, Mode, Notification, NotifLevel,
    PresenceInfo, PresenceKind, RoomPage, RoomState, Screen, UnlockComputed,
};

/// Material identitas milik sendiri (tersedia setelah unlock).
///
/// `noise_sk` dan `tor_client_auth_secret` adalah secret — ZeroizeOnDrop (SEC-04).
#[derive(zeroize::ZeroizeOnDrop)]
pub struct SelfKeys {
    #[zeroize(skip)]
    pub fingerprint: String,
    pub noise_sk: [u8; 32],
    #[zeroize(skip)]
    pub noise_pub: [u8; 32],
    #[zeroize(skip)]
    pub ed25519_pub: [u8; 32],
    #[zeroize(skip)]
    pub invite: String,
    /// x25519 pubkey client auth (SEC-13) — dibagikan lewat invite v2.
    #[zeroize(skip)]
    pub tor_client_auth_pub: [u8; 32],
    /// x25519 secret seed untuk decrypt restricted descriptor peer.
    pub tor_client_auth_secret: [u8; 32],
}

#[derive(Clone, Copy)]
pub enum ConnectKind {
    Auto,
    Listen(u16),
    Dial(SocketAddr),
}

impl ConnectKind {
    /// NET-1: petakan ke `LanMode` dengan mempertimbangkan apakah LAN diaktifkan.
    /// LAN kini opt-in (default OFF): `Auto` tanpa `--lan` → `Off` (Tor-only,
    /// tidak ada broadcast mDNS sama sekali). `--listen`/`--dial` (mode testing)
    /// selalu LAN eksplisit.
    pub fn to_lan_mode(self, lan_enabled: bool) -> LanMode {
        match self {
            ConnectKind::Auto if lan_enabled => LanMode::Auto,
            ConnectKind::Auto => LanMode::Off,
            ConnectKind::Listen(p) => LanMode::Listen(p),
            ConnectKind::Dial(a) => LanMode::Dial(a),
        }
    }
}

pub(crate) struct App {
    pub keys: Option<SelfKeys>,
    pub vault_path: PathBuf,
    /// TorClient ter-bootstrap (belum tentu ada onion service). Ada begitu
    /// bootstrap background selesai; dipakai untuk launch service + inject key.
    pub tor_client: Option<BootstrappedTor>,
    pub tor: Option<Arc<TorContext>>,
    pub tor_connecting: bool,
    /// Tick saat `tor_connecting` pertama jadi true (bootstrap+launch service
    /// awal, satu fase berkelanjutan — lihat `trigger_service_launch`). Dipakai
    /// UI untuk tampilkan elapsed time & hint diagnostik pada tunggu lama,
    /// supaya jelas ini proses jaringan Tor yang lambat (bukan macet).
    pub tor_connecting_start_tick: Option<u64>,
    /// SEC-13: true saat onion service di-restart untuk update restricted discovery.
    pub tor_restarting: bool,
    /// True saat ada task launch/relaunch onion service yang sedang berjalan —
    /// guard supaya tidak ada dua launch bersamaan (nickname sama = lock collision).
    pub(super) tor_service_pending: bool,
    /// Sender untuk menerima hasil launch/relaunch service dari background task.
    pub(super) tor_restart_result_tx: mpsc::UnboundedSender<Result<Arc<TorContext>, String>>,
    pub connect_kind: ConnectKind,
    /// NET-1: LAN discovery aktif? Default false (opt-in via `--lan`). Bila false,
    /// tidak ada advertise/browse mDNS — identitas tak disiarkan ke LAN.
    pub lan_enabled: bool,

    pub screen: Screen,
    pub splash_ticks: u64,
    pub tick_count: u64,
    pub init_step: u8,
    pub init_start_tick: u64,

    pub pass_input: String,
    pub pass_confirm: String,
    /// M6: passphrase PM (slot A) — untuk Create multi-phase dan Migrate.
    pub pm_pass_input: String,
    pub pm_pass_confirm: String,
    /// M6: fase saat ini dalam Create flow.
    pub create_phase: CreatePhase,
    pub auth_error: Option<String>,

    pub contacts: Vec<Contact>,
    pub selected: usize,
    pub mode: Mode,
    pub room: RoomState,
    /// CX (v0.7): fase koneksi terakhir yang dilaporkan `transport::establish()`
    /// selama `RoomState::Connecting` — dasar status granular di UI (LAN
    /// mencari / dial Tor percobaan ke-N / menunggu peer). None = belum ada
    /// laporan (tampilkan teks generik).
    pub connect_phase: Option<crate::transport::EstablishPhase>,
    /// Tick saat percobaan koneksi room dimulai — untuk elapsed di status,
    /// pola sama dengan `tor_connecting_start_tick` (v0.5.7).
    pub connect_started_tick: Option<u64>,
    /// PS (v0.7): ed25519 pubkey kontak room saat ini — kunci update presence.
    pub current_peer_pub: Option<[u8; 32]>,
    /// PS (v0.7): presence pasif per kontak, keyed ed25519 pubkey. RAM-only,
    /// per-run; TIDAK pernah diserialisasi ke disk (PS-D04) dan TIDAK memicu
    /// koneksi jaringan apa pun (PS-D01) — murni derivat sesi yang terjadi.
    pub presence: std::collections::HashMap<[u8; 32], PresenceInfo>,
    /// M10: true bila koneksi room saat ini tersambung via Tor sebagai
    /// initiator — dasar inferensi "perangkat peer online" saat handshake sunyi.
    pub hs_tor_initiator: bool,
    /// M10: tick saat state Handshaking dimulai — gate pesan "menunggu peer
    /// membuka room" (baru tampil setelah beberapa detik, bukan seketika).
    pub handshake_started_tick: Option<u64>,
    pub peer_name: Option<String>,
    pub messages: Vec<ChatLine>,
    pub input: String,
    pub add_buffer: String,
    /// UX-01: buffer untuk rename kontak.
    pub rename_buffer: String,
    pub notification: Option<Notification>,
    pub show_invite: bool,
    pub conn_task: Option<tokio::task::JoinHandle<()>>,
    pub contacts_key: Option<[u8; 32]>,
    /// L-06: KDF lama (raw-hash), dipakai HANYA sebagai fallback baca file
    /// kontak yang ditulis sebelum migrasi ke HKDF. `load_contacts_into`
    /// mencoba `contacts_key` (HKDF baru) dulu; bila gagal, coba ini; bila
    /// berhasil, re-save otomatis menulis ulang dengan key baru.
    pub contacts_key_legacy: Option<[u8; 32]>,
    pub pending_delete: Option<usize>,
    pub show_onboard_after_init: bool,
    pub obfs4_status: Obfs4Status,
    pub panic_armed_tick: Option<u64>,
    pub should_panic_wipe: bool,
    /// MEM-2: true bila mlock gagal → secret bisa ter-swap ke disk. Ditampilkan
    /// sebagai badge peringatan agar tidak ada rasa aman palsu.
    pub mlock_failed: bool,

    // ─── M6: Password Manager state ──────────────────────────────────────
    /// Entri PM yang sedang aktif di memori (di-zeroize saat panic wipe).
    pub pm_entries: Vec<PmEntry>,
    pub pm_selected: usize,
    /// v3: master key (Argon2 output) untuk slot PM aktif — dipakai derive kunci
    /// slot saat menyimpan. Zeroize saat drop.
    pub pm_master: Option<zeroize::Zeroizing<[u8; 32]>>,
    /// v3: indeks slot PM aktif tempat entri disimpan/diperbarui.
    pub pm_slot: Option<usize>,
    /// Bytes vault v3 saat ini (untuk update slot PM tanpa menyentuh slot lain).
    pub pm_vault_bytes: Option<Box<[u8; vault::VAULT_V3_SIZE]>>,
    /// Tick saat password di-reveal untuk auto-hide 5 detik (50 tick).
    pub pm_reveal_tick: Option<u64>,
    /// Entri yang menunggu konfirmasi hapus.
    pub pm_pending_delete: Option<usize>,
    /// Filter pencarian — kosong = tampilkan semua.
    pub pm_search: String,
    pub pm_search_active: bool,
    // Form tambah entri baru
    pub pm_add_service: String,
    pub pm_add_username: String,
    pub pm_add_password: String,
    /// Field aktif di form PmAdd: 0=service, 1=username, 2=password, 3=backup codes.
    pub pm_add_field: u8,
    /// Backup codes yang sedang diketik di form tambah (step 4).
    pub pm_add_codes: Vec<String>,
    pub pm_add_code_input: String,

    // ─── PM Codes modal ──────────────────────────────────────────────────
    /// True saat modal backup codes terbuka.
    pub pm_codes_open: bool,
    /// Indeks code yang sedang dipilih dalam modal.
    pub pm_codes_selected: usize,
    /// True saat user sedang mengetik code baru di modal.
    pub pm_codes_add_mode: bool,
    /// Buffer input code baru di modal.
    pub pm_codes_input: String,

    // ─── Migrasi vault lama (v1/v2) → v3 ─────────────────────────────────
    /// Bundle sementara selama migrasi (dibuang setelah migrasi selesai).
    pub migration_bundle: Option<KeyBundle>,
    /// Fase migrasi: 0=masukkan PM pass, 1=konfirmasi PM pass.
    pub migration_phase: u8,

    // ─── Async unlock ─────────────────────────────────────────────────────
    /// Receiver hasil KDF dari background thread (aktif hanya saat Screen::Unlocking).
    pub unlock_rx: Option<mpsc::UnboundedReceiver<UnlockComputed>>,
    /// Receiver hasil registrasi vault baru dari background thread (aktif
    /// hanya saat Screen::Creating) — sama pola dengan `unlock_rx`.
    pub create_rx: Option<mpsc::UnboundedReceiver<CreateComputed>>,
    /// Receiver hasil migrasi vault v1/v2->v3 dari background thread (aktif
    /// hanya saat Screen::Migrating) — sama pola dengan `create_rx`, channel
    /// terpisah karena alur & bookkeeping sukses-nya berbeda dari registrasi.
    pub migrate_rx: Option<mpsc::UnboundedReceiver<CreateComputed>>,

    // ─── FT-01: File Transfer ─────────────────────────────────────────────
    /// State UI transfer file aktif (sisi pengirim atau penerima).
    pub file_transfer: FileTransferUiState,
    /// True jika peer mengumumkan dukungan file_transfer saat capability negotiation.
    pub peer_ft_capable: bool,
    /// Buffer path file saat Mode::SendFile prompt aktif.
    pub send_file_buffer: String,
    /// Bytes gambar yang menunggu render via viuer (setelah user pilih [L]).
    /// Dibaca dan di-drop di event loop utama setelah terminal.draw().
    pub pending_image_render: Option<Vec<u8>>,

    // ─── UX: Chat scroll + Reply ──────────────────────────────────────────
    /// Jumlah baris visual yang di-scroll ke atas dari bawah (0 = posisi
    /// bawah / terbaru). Satuan = baris terminal setelah word-wrap.
    pub chat_scroll: usize,
    /// Dimensi (width, height) viewport pesan chat, dicatat oleh
    /// `render_chat_panel` tiap frame. `Cell` karena render menerima `&App`;
    /// event loop single-threaded sehingga aman. Dipakai key handler untuk
    /// hitung baris visual wrap-aware (lihat `msg_visual_rows`).
    pub chat_viewport: std::cell::Cell<(u16, u16)>,
    /// Jumlah pesan baru (non-Me) yang masuk saat user sedang scroll ke atas —
    /// ditampilkan sebagai indikator "↓ N pesan baru". Reset saat kembali ke bawah.
    pub unread_below: usize,
    /// Teks kutipan yang sedang dibalas; None jika tidak dalam mode reply.
    /// Format di wire: `↩ "quote…"\nactual_reply`
    pub replying_to: Option<String>,
    /// Indeks pesan (di `messages`) yang sedang disorot dalam mode "pilih pesan
    /// untuk dibalas" (Ctrl+R). None = mode pilih tidak aktif.
    pub select_reply_idx: Option<usize>,

    // ─── UX: Halaman ruang tunggu (Tab) ───────────────────────────────────
    /// Halaman aktif di dalam room: Chat (default) atau Waiting (halaman 2
    /// netral). Perpindahan manual via Tab; tidak pernah otomatis.
    pub room_page: RoomPage,
    /// Jumlah pesan masuk (non-Me) selagi user berada di halaman Waiting —
    /// ditampilkan sebagai indikator kecil di pojok halaman.
    pub page_unread: usize,

    // ─── UX: Mode buram (Ctrl+B) ──────────────────────────────────────────
    /// True saat mode buram aktif: semua pesan kecuali beberapa yang terbaru
    /// (BLUR_KEEP_RECENT) diredupkan — anti shoulder-surf.
    pub blur_enabled: bool,
    /// True bila mode buram disinkronkan dengan peer (berlaku kedua sisi,
    /// via frame TYPE_BLUR). False = hanya perangkat ini.
    pub blur_synced: bool,
    /// True saat prompt pilihan cakupan ([L] lokal / [B] berdua) terbuka.
    pub blur_prompt_open: bool,
    /// True bila peer mengumumkan dukungan "blur" saat capability negotiation.
    pub peer_blur_capable: bool,

    // ─── UX: Cari pesan (Ctrl+S) ──────────────────────────────────────────
    /// True saat mode cari aktif — semua ketikan diarahkan ke `search_query`.
    pub search_active: bool,
    /// Query pencarian (substring, case-insensitive ASCII).
    pub search_query: String,
    /// Indeks pesan (ascending) yang cocok dengan query saat ini.
    pub search_matches: Vec<usize>,
    /// Posisi match yang sedang disorot — indeks ke `search_matches`.
    pub search_cursor: usize,

    // ─── LEAK-2: Clipboard higienis ───────────────────────────────────────
    /// Tick saat clipboard harus di-auto-clear (None = tak ada yang perlu).
    pub clipboard_clear_at: Option<u64>,
    /// Salinan rahasia yang kita taruh di clipboard — untuk verifikasi sebelum
    /// clear agar tidak menimpa copy lain milik user. Zeroize saat drop.
    pub clipboard_owned: Option<zeroize::Zeroizing<String>>,
}

impl App {
    pub(super) fn new(
        vault_path: PathBuf,
        vault_exists: bool,
        connect_kind: ConnectKind,
        lan_enabled: bool,
        contacts: Vec<Contact>,
        tor_restart_result_tx: mpsc::UnboundedSender<Result<Arc<TorContext>, String>>,
    ) -> Self {
        let screen = if vault_exists { Screen::Unlock } else { Screen::Create };
        Self {
            keys: None,
            vault_path,
            tor_client: None,
            tor: None,
            tor_connecting: false,
            tor_connecting_start_tick: None,
            tor_restarting: false,
            tor_service_pending: false,
            tor_restart_result_tx,
            connect_kind,
            lan_enabled,
            screen,
            splash_ticks: 0,
            tick_count: 0,
            init_step: 0,
            init_start_tick: 0,
            // ZERO-1: kapasitas tetap agar push per-karakter tidak me-realokasi
            // (realokasi meninggalkan salinan passphrase parsial di heap lama).
            pass_input: String::with_capacity(128),
            pass_confirm: String::with_capacity(128),
            pm_pass_input: String::with_capacity(128),
            pm_pass_confirm: String::with_capacity(128),
            create_phase: CreatePhase::AlterPass,
            auth_error: None,
            contacts,
            selected: 0,
            mode: Mode::Browsing,
            room: RoomState::None,
            connect_phase: None,
            connect_started_tick: None,
            current_peer_pub: None,
            presence: std::collections::HashMap::new(),
            hs_tor_initiator: false,
            handshake_started_tick: None,
            peer_name: None,
            messages: Vec::new(),
            input: String::new(),
            add_buffer: String::new(),
            rename_buffer: String::new(),
            notification: None,
            show_invite: false,
            conn_task: None,
            contacts_key: None,
            contacts_key_legacy: None,
            pending_delete: None,
            show_onboard_after_init: false,
            obfs4_status: crate::transport::obfs4::detect(),
            panic_armed_tick: None,
            should_panic_wipe: false,
            mlock_failed: false,
            pm_entries: Vec::new(),
            pm_selected: 0,
            pm_master: None,
            pm_slot: None,
            pm_vault_bytes: None,
            pm_reveal_tick: None,
            pm_pending_delete: None,
            pm_search: String::new(),
            pm_search_active: false,
            pm_add_service: String::new(),
            pm_add_username: String::new(),
            pm_add_password: String::new(),
            pm_add_field: 0,
            pm_add_codes: Vec::new(),
            pm_add_code_input: String::new(),
            pm_codes_open: false,
            pm_codes_selected: 0,
            pm_codes_add_mode: false,
            pm_codes_input: String::new(),
            migration_bundle: None,
            migration_phase: 0,
            unlock_rx: None,
            create_rx: None,
            migrate_rx: None,
            file_transfer: FileTransferUiState::None,
            peer_ft_capable: false,
            send_file_buffer: String::new(),
            pending_image_render: None,
            chat_scroll: 0,
            chat_viewport: std::cell::Cell::new((0, 0)),
            unread_below: 0,
            replying_to: None,
            select_reply_idx: None,
            room_page: RoomPage::Chat,
            page_unread: 0,
            blur_enabled: false,
            blur_synced: false,
            blur_prompt_open: false,
            peer_blur_capable: false,
            search_active: false,
            search_query: String::new(),
            search_matches: Vec::new(),
            search_cursor: 0,
            clipboard_clear_at: None,
            clipboard_owned: None,
        }
    }

    pub fn tor_active(&self) -> bool {
        self.tor.is_some()
    }

    /// Detik berlalu sejak fase bootstrap+launch Tor mulai, atau `None` bila
    /// tidak sedang menyambung. Tick interval = 100ms (lihat `tick` di `run`).
    pub fn tor_connecting_elapsed_secs(&self) -> Option<u64> {
        self.tor_connecting_start_tick
            .map(|start| self.tick_count.saturating_sub(start) / 10)
    }

    /// CX (v0.7): detik berlalu sejak percobaan koneksi room dimulai.
    pub fn connect_elapsed_secs(&self) -> Option<u64> {
        self.connect_started_tick
            .map(|start| self.tick_count.saturating_sub(start) / 10)
    }

    /// CX (v0.7): onion service jalan DAN diyakini reachable (descriptor
    /// ter-publish). Badge ONLINE hanya untuk kondisi ini; service yang masih
    /// publikasi descriptor tampil sebagai PUBLISHING.
    pub fn tor_reachable(&self) -> bool {
        self.tor.as_ref().is_some_and(|t| t.service_reachable())
    }

    /// PS (v0.7): catat "barusan ada sesi" dengan kontak room saat ini.
    /// Dipanggil pada Active/PeerLeft/Closed — semuanya pasca-handshake, jadi
    /// identitas kontak sudah terbukti kriptografis (bukan sekadar dial).
    pub fn touch_presence(&mut self) {
        if let Some(pk) = self.current_peer_pub {
            self.presence.insert(
                pk,
                PresenceInfo { kind: PresenceKind::Session, last_tick: self.tick_count },
            );
        }
    }

    /// M10: catat "perangkat peer terjangkau" — dial Tor sukses saat kita
    /// mencoba connect. Derivat percobaan yang memang kita lakukan, bukan
    /// probe. Tidak menimpa catatan Session yang lebih baru... sebenarnya
    /// kronologis: event ini selalu mendahului Active, jadi insert polos aman.
    pub fn touch_presence_device(&mut self) {
        if let Some(pk) = self.current_peer_pub {
            self.presence.insert(
                pk,
                PresenceInfo { kind: PresenceKind::DeviceReachable, last_tick: self.tick_count },
            );
        }
    }

    /// PS (v0.7)/M10: label waktu kasar untuk daftar kontak. Sengaja kasar
    /// (bukan timestamp presisi) dan tanpa kata "offline" — ALTER tidak tahu
    /// kontak offline dan tidak boleh mengaku tahu. Kind membedakan makna:
    /// Session = "N mnt" (terakhir sesi), DeviceReachable = "on N mnt"
    /// (perangkatnya terlihat aktif saat percobaan connect terakhir).
    pub fn presence_label(&self, ed25519_pub: &[u8; 32]) -> Option<String> {
        let info = self.presence.get(ed25519_pub)?;
        let secs = self.tick_count.saturating_sub(info.last_tick) / 10;
        let t = if secs < 60 {
            "baru saja".to_string()
        } else if secs < 3600 {
            format!("{} mnt", secs / 60)
        } else {
            format!("{} jam", secs / 3600)
        };
        Some(match info.kind {
            PresenceKind::Session => t,
            PresenceKind::DeviceReachable => format!("on {t}"),
        })
    }

    /// M10: detik sejak state Handshaking dimulai.
    pub fn handshake_elapsed_secs(&self) -> Option<u64> {
        self.handshake_started_tick
            .map(|start| self.tick_count.saturating_sub(start) / 10)
    }

    /// MEM-1/SEC-04: kunci halaman memori berisi secret ke RAM SETELAH secret
    /// berada di lokasi finalnya di `App`. mlock harus menempel pada alamat tempat
    /// secret benar-benar hidup — memanggilnya pada variabel lokal `build_self_keys`
    /// hanya mengunci alamat stack sementara yang basi setelah struct di-move.
    /// Idempoten; aman dipanggil berulang.
    pub(super) fn lock_secrets(&mut self) {
        let mut ok = true;
        if let Some(k) = self.keys.as_mut() {
            ok &= platform::try_mlock(k.noise_sk.as_mut_ptr(), 32);
            ok &= platform::try_mlock(k.tor_client_auth_secret.as_mut_ptr(), 32);
        }
        if let Some(m) = self.pm_master.as_mut() {
            ok &= platform::try_mlock(m.as_mut_ptr(), 32);
        }
        if !ok {
            self.mlock_failed = true; // MEM-2: surface ke badge peringatan
        }
    }

    pub(crate) fn set_notif_error(&mut self, text: impl Into<String>) {
        self.notification = Some(Notification::error(text));
    }
    pub(crate) fn set_notif_success(&mut self, text: impl Into<String>) {
        self.notification = Some(Notification::success(self.tick_count, text));
    }
    pub(crate) fn set_notif_info(&mut self, text: impl Into<String>) {
        self.notification = Some(Notification::info(self.tick_count, text));
    }
    pub(crate) fn set_notif_warn(&mut self, text: impl Into<String>) {
        self.notification = Some(Notification {
            level: NotifLevel::Warn,
            text: text.into(),
            dismiss_at: Some(self.tick_count + 80), // 8 detik (80 × 100ms)
        });
    }
}

pub fn build_self_keys(bundle: &KeyBundle, onion: Option<&str>) -> SelfKeys {
    let ed_pub = bundle.identity.public_key().to_bytes();
    let noise_pub = bundle.noise.public_bytes();
    let noise_sk = bundle.noise.secret_bytes();
    let cap_pub = contacts::derive_tor_client_auth_pub(bundle);
    let cap_secret = contacts::derive_tor_client_auth_secret_seed(bundle);
    let invite = contacts::encode_invite(&ed_pub, &noise_pub, &cap_pub, onion);
    // MEM-1: JANGAN mlock di sini — `sk` di-return by value lalu di-move ke
    // `App`, jadi alamat stack ini akan basi. mlock dilakukan lewat
    // `App::lock_secrets()` SETELAH secret berada di lokasi finalnya.
    SelfKeys {
        fingerprint: contacts::fingerprint(&ed_pub),
        noise_sk,
        noise_pub,
        ed25519_pub: ed_pub,
        invite,
        tor_client_auth_pub: cap_pub,
        tor_client_auth_secret: cap_secret,
    }
}

/// Bangun ulang invite code menyertakan onion address dan client_auth_pub bila siap.
pub(super) fn refresh_invite(app: &mut App) {
    let onion = app.tor.as_ref().map(|t| t.onion_address.clone());
    if let Some(k) = app.keys.as_mut() {
        k.invite =
            contacts::encode_invite(&k.ed25519_pub, &k.noise_pub, &k.tor_client_auth_pub, onion.as_deref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // NET-1: LAN opt-in — Auto tanpa --lan HARUS Off (tak broadcast mDNS).
    #[test]
    fn connectkind_lan_opt_in_default_off() {
        assert!(matches!(ConnectKind::Auto.to_lan_mode(false), LanMode::Off));
        assert!(matches!(ConnectKind::Auto.to_lan_mode(true), LanMode::Auto));
        // Mode testing eksplisit selalu LAN, apa pun lan_enabled.
        assert!(matches!(ConnectKind::Listen(9).to_lan_mode(false), LanMode::Listen(9)));
        let addr = "127.0.0.1:1".parse().unwrap();
        assert!(matches!(ConnectKind::Dial(addr).to_lan_mode(false), LanMode::Dial(_)));
    }
}
