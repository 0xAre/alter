use std::io::{self, Write};
use std::net::SocketAddr;
use std::path::PathBuf;

use tokio::sync::mpsc;

use zeroize::Zeroizing;

use alter::{contacts, platform, tui};
use alter::contacts::Contact;
use alter::error::Error;
use alter::identity::keypair::KeyBundle;
use alter::identity::vault;
use alter::transport::tor::{BootstrappedTor, TorContext};
use alter::tui::{build_self_keys, ConnectKind};

/// Argumen command line (parser manual — tanpa clap demi binary kecil).
struct Args {
    /// Subcommand `id`: cetak invite code lalu keluar.
    print_id: bool,
    vault_path: PathBuf,
    connect: ConnectKind,
    add_invite: Option<String>,
    add_name: Option<String>,
    /// Online (Tor) default aktif; `--offline` mematikannya (LAN murni).
    offline: bool,
    /// SEC-09: nama proses generik — visible di `ps aux` / Task Manager.
    process_name: Option<String>,
    /// AF-1d: simpan state/cache Tor di direktori sementara (tmpfs/OS temp) yang
    /// dihapus saat keluar — tidak ada kunci onion service persisten di disk.
    /// Konsekuensi: alamat .onion berganti tiap sesi (invite harus dibagi ulang).
    ephemeral_tor: bool,
    /// NET-1: LAN discovery (mDNS) opt-in. Default OFF — tanpa `--lan`, ALTER tidak
    /// menyiarkan/mem-browse identitas di LAN (hanya Tor). Implisit true bila
    /// `--offline` / `--listen` / `--dial`.
    lan_enabled: bool,
}

/// Home directory cross-platform (USERPROFILE di Windows, HOME di Unix).
fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Lokasi data default: `~/.alter`. Vault & state Tor disimpan di sini supaya
/// `alter` dari folder mana pun membuka identitas yang sama (zero-setup).
fn default_data_dir() -> PathBuf {
    home_dir().join(".alter")
}

fn default_vault_path() -> PathBuf {
    default_data_dir().join("id.key")
}

impl Args {
    fn parse() -> Result<Self, String> {
        let mut print_id = false;
        // AF-1c: lacak --vault & --data-dir terpisah; vault_path dihitung di akhir
        // dengan presedensi --vault > --data-dir/ALTER_DATA_DIR > default.
        let mut vault_arg: Option<PathBuf> = None;
        let mut data_dir_arg: Option<PathBuf> = None;
        let mut listen: Option<u16> = None;
        let mut dial: Option<SocketAddr> = None;
        let mut add_invite = None;
        let mut add_name = None;
        let mut offline = false;
        let mut process_name: Option<String> = None;
        let mut ephemeral_tor = false;
        let mut lan_flag = false;

        let mut it = std::env::args().skip(1);
        while let Some(arg) = it.next() {
            match arg.as_str() {
                "id" => print_id = true,
                "--vault" => {
                    vault_arg = Some(PathBuf::from(
                        it.next().ok_or("--vault butuh argumen path")?,
                    ));
                }
                "--data-dir" => {
                    data_dir_arg = Some(PathBuf::from(
                        it.next().ok_or("--data-dir butuh argumen path")?,
                    ));
                }
                "--ephemeral-tor" => ephemeral_tor = true,
                "--lan" => lan_flag = true,
                "--listen" => {
                    let p = it.next().ok_or("--listen butuh argumen port")?;
                    listen = Some(p.parse().map_err(|_| "port tidak valid")?);
                }
                "--dial" => {
                    let a = it.next().ok_or("--dial butuh argumen ip:port")?;
                    dial = Some(a.parse().map_err(|_| "alamat tidak valid")?);
                }
                "--add" => {
                    add_invite = Some(it.next().ok_or("--add butuh invite code")?);
                }
                "--name" => {
                    add_name = Some(it.next().ok_or("--name butuh nickname")?);
                }
                "--offline" => offline = true,
                "--process-name" => {
                    process_name = Some(it.next().ok_or("--process-name butuh argumen nama")?.to_string());
                }
                "--tor" => {} // diterima tapi no-op: online sudah default
                // VER (v0.7): cetak versi lalu keluar sukses — tanpa menyentuh
                // vault/Tor/jaringan. exit 0 (konvensi --version), beda dari
                // jalur Err(help_text()) yang exit 2.
                "--version" | "-V" => {
                    println!("alter {}", alter::VERSION);
                    std::process::exit(0);
                }
                "-h" | "--help" => return Err(help_text()),
                other => return Err(format!("argumen tidak dikenal: {other}\n\n{}", help_text())),
            }
        }

        let connect = match (listen, dial) {
            (Some(_), Some(_)) => return Err("--listen dan --dial tidak bisa bersamaan".into()),
            (Some(p), None) => ConnectKind::Listen(p),
            (None, Some(a)) => ConnectKind::Dial(a),
            (None, None) => ConnectKind::Auto,
        };

        // NET-1: LAN opt-in. Aktif hanya bila diminta eksplisit (--lan), atau
        // implisit oleh mode yang memang butuh LAN (--offline / --listen / --dial).
        let lan_enabled = lan_flag
            || offline
            || matches!(connect, ConnectKind::Listen(_) | ConnectKind::Dial(_));

        // AF-1c: resolusi lokasi vault. --data-dir bisa juga dari env ALTER_DATA_DIR
        // (memudahkan menaruh seluruh data di volume terenkripsi dengan nama netral).
        let data_dir = data_dir_arg
            .or_else(|| std::env::var_os("ALTER_DATA_DIR").map(PathBuf::from));
        let vault_path = match (vault_arg, data_dir) {
            (Some(v), _) => v,
            (None, Some(d)) => d.join("id.key"),
            (None, None) => default_vault_path(),
        };

        Ok(Args {
            print_id,
            vault_path,
            connect,
            add_invite,
            add_name,
            offline,
            process_name,
            ephemeral_tor,
            lan_enabled,
        })
    }
}

fn help_text() -> String {
    format!(
        "\
ALTER v{} — serverless encrypted P2P terminal chat

Penggunaan:
  alter [opsi]            Jalankan TUI
  alter id [opsi]         Cetak invite code lalu keluar

Opsi:
  --vault <path>          Lokasi file vault (default: ~/.alter/id.key)
  --data-dir <path>       Base direktori data (vault + state Tor). Taruh di volume
                          terenkripsi untuk anti-forensik. Env: ALTER_DATA_DIR
  --ephemeral-tor         State Tor di direktori sementara (dihapus saat keluar) —
                          tanpa kunci onion persisten; alamat .onion ganti tiap sesi
  --add <invite>          Pra-muat satu kontak dari invite code
  --name <nickname>       Nickname untuk kontak --add
  --listen <port>         Paksa mode responder (listen) — untuk testing 1 mesin
  --dial <ip:port>        Paksa mode initiator (dial langsung) — untuk testing
  --lan                   Aktifkan LAN discovery (mDNS). Default OFF (opt-in) —
                          tanpa ini identitas TIDAK disiarkan ke LAN (hanya Tor)
  --offline               Matikan Tor (LAN murni; tak butuh internet; implikasikan --lan)
  --process-name <name>   Ubah nama proses terlihat (SEC-09). CATATAN: hanya
                          mengubah comm/thread-name (Linux/macOS) atau judul
                          konsol (Windows) — `ps aux`/`/proc/<pid>/cmdline`
                          (Linux) dan kolom Task Manager (Windows) TETAP
                          menampilkan baris perintah asli, termasuk flag ini
  --version, -V           Cetak versi lalu keluar
  -h, --help              Tampilkan bantuan ini

Default: ONLINE via Tor saja (LAN opt-in — pakai --lan untuk discovery lokal).
Tor bootstrap di latar belakang — TUI langsung jalan, badge berubah saat siap.
Passphrase id dibaca dari env ALTER_PASSPHRASE (dihapus dari environment
proses ini segera setelah dibaca). Peringatan: passphrase via env var tetap
bisa terbaca proses lain lewat /proc/<pid>/environ dan terwariskan ke child
process — pakai hanya untuk automasi tepercaya, bukan mesin bersama.",
        alter::VERSION
    )
}

/// Base direktori sementara untuk state Tor ephemeral (AF-1d). Deterministik
/// per-proses supaya `tor_dirs` dan guard cleanup menunjuk lokasi yang sama.
fn ephemeral_tor_base() -> PathBuf {
    std::env::temp_dir().join(format!("alter-eph-{}", std::process::id()))
}

/// Hitung path absolut (string) untuk cache & state dir Tor, diturunkan dari
/// nama file vault supaya dua instance (vault berbeda) tidak bentrok state.
///
/// `ephemeral` (AF-1d): letakkan di direktori sementara OS alih-alih di samping
/// vault — tidak ada kunci onion service persisten yang tertinggal di disk.
fn tor_dirs(vault_path: &std::path::Path, ephemeral: bool) -> (String, String) {
    let stem = vault_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "alter".to_string());
    let base = if ephemeral {
        ephemeral_tor_base()
    } else {
        let parent = vault_path.parent().filter(|p| !p.as_os_str().is_empty());
        match parent {
            Some(p) => p.to_path_buf(),
            None => std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        }
    };
    let cache = base.join(format!("{stem}-tcache"));
    let state = base.join(format!("{stem}-tstate"));
    (
        cache.to_string_lossy().to_string(),
        state.to_string_lossy().to_string(),
    )
}

/// Guard: hapus direktori state Tor ephemeral saat keluar (best-effort). Drop
/// berjalan pada return normal & unwind panic (bukan `process::exit`).
struct EphemeralTorCleanup(Option<PathBuf>);
impl Drop for EphemeralTorCleanup {
    fn drop(&mut self) {
        if let Some(p) = &self.0 {
            let _ = std::fs::remove_dir_all(p);
        }
    }
}

/// Baca passphrase tanpa echo: dari env (otomasi) atau crossterm raw mode (interaktif).
/// M4: menggantikan stdin read_line yang ter-echo. Return Zeroizing<String> agar
/// passphrase otomatis di-wipe dari memori saat tidak lagi dibutuhkan.
fn read_passphrase(prompt: &str) -> Result<Zeroizing<String>, Error> {
    use crossterm::event::{self, Event, KeyCode, KeyEventKind};
    use crossterm::terminal::{disable_raw_mode, enable_raw_mode};

    if let Ok(p) = std::env::var("ALTER_PASSPHRASE") {
        // L-02: hapus segera dari environment proses ini agar tidak terus
        // terwariskan ke child process yang di-spawn setelahnya. Tidak
        // menghapus dari /proc/<pid>/environ milik proses SAAT INI (kernel
        // menyimpan snapshot awal) — itu batasan platform, bukan bug di sini.
        std::env::remove_var("ALTER_PASSPHRASE");
        return Ok(Zeroizing::new(p));
    }

    print!("{prompt}");
    io::stdout().flush().ok();

    enable_raw_mode()?;
    // ZERO-1: kapasitas tetap → push tak me-realokasi (hindari fragmen di heap).
    let mut pass = Zeroizing::new(String::with_capacity(128));
    loop {
        match event::read() {
            Ok(Event::Key(k)) if k.kind == KeyEventKind::Press => match k.code {
                KeyCode::Enter => break,
                KeyCode::Char(c) => pass.push(c),
                KeyCode::Backspace => { pass.pop(); }
                KeyCode::Esc => {
                    disable_raw_mode().ok();
                    println!();
                    return Err(Error::KeyDerivation); // dibatalkan user
                }
                _ => {}
            },
            Err(e) => {
                disable_raw_mode().ok();
                return Err(Error::Io(e));
            }
            _ => {}
        }
    }
    disable_raw_mode().ok();
    println!(); // newline setelah input tersembunyi
    Ok(pass)
}

/// Muat vault dari disk, atau buat identitas baru bila belum ada.
fn load_or_create_vault(path: &std::path::Path) -> Result<KeyBundle, Error> {
    use vault::{VaultOpenResult, VaultOpenResultV3, VaultVersion};

    if path.exists() {
        let raw = vault::read_vault_raw(path)?;
        let pass = read_passphrase("Passphrase: ")?;
        match vault::detect_version(&raw) {
            VaultVersion::V1 => {
                let bytes: [u8; vault::VAULT_SIZE] =
                    raw.try_into().map_err(|_| Error::Decryption)?;
                vault::unseal(&bytes, pass.as_bytes())
            }
            VaultVersion::V2 => {
                let bytes: [u8; vault::VAULT_V2_SIZE] =
                    raw.try_into().map_err(|_| Error::Decryption)?;
                match vault::open_v2(&bytes, pass.as_bytes()) {
                    VaultOpenResult::AlterMode(bundle) => Ok(bundle),
                    _ => Err(Error::Decryption),
                }
            }
            VaultVersion::V3 => {
                // Box (heap): vault v3 ~129 KB — jangan di stack (overflow thread utama).
                let bytes: Box<[u8; vault::VAULT_V3_SIZE]> =
                    raw.into_boxed_slice().try_into().map_err(|_| Error::Decryption)?;
                match vault::open_v3(&bytes, pass.as_bytes()) {
                    VaultOpenResultV3::AlterMode(bundle) => Ok(bundle),
                    // `id` hanya butuh identitas ALTER; passphrase PM/decoy ditolak.
                    _ => Err(Error::Decryption),
                }
            }
            VaultVersion::Unknown => Err(Error::Decryption),
        }
    } else {
        println!("Vault tidak ditemukan di {}.", path.display());
        println!("Membuat identitas baru (format v3 multi-slot).");
        let pass_b = read_passphrase("Buat passphrase utama: ")?;
        if pass_b.is_empty() {
            return Err(Error::KeyDerivation);
        }
        let pass_a = read_passphrase("Buat passphrase Password Manager (decoy): ")?;
        if pass_a.is_empty() {
            return Err(Error::KeyDerivation);
        }
        let bundle = KeyBundle::generate();
        let vault_bytes = vault::create_v3(&bundle, pass_b.as_bytes(), pass_a.as_bytes())?;
        vault::write_vault_v3(path, &vault_bytes)?;
        println!("Identitas dibuat dan disimpan.");
        Ok(bundle)
    }
}

async fn real_main(args: Args) -> Result<(), Error> {
    // Pastikan folder data (mis. ~/.alter) ada sebelum tulis vault / state Tor.
    if let Some(parent) = args.vault_path.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = std::fs::create_dir_all(parent);
            // CFG-1: di Unix, kunci direktori data ke 0700 agar fs-mistrust arti
            // menerima state dir (kunci onion) & user lain tak bisa membacanya.
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
            }
        }
    }

    let online = !args.offline;

    // Setup global untuk Tor (idempotent). Dilakukan sekali sebelum bootstrap.
    if online {
        // rustls perlu CryptoProvider default terpasang sebelum dipakai arti.
        let _ = rustls::crypto::ring::default_provider().install_default();
    }

    // AF-1d: bila ephemeral, hapus direktori state Tor sementara saat keluar.
    let _eph_cleanup = if online && args.ephemeral_tor {
        EphemeralTorCleanup(Some(ephemeral_tor_base()))
    } else {
        EphemeralTorCleanup(None)
    };

    // Subcommand `id`: butuh onion sinkron (bootstrap dulu bila online).
    if args.print_id {
        let onion = if online {
            let (cache_dir, state_dir) = tor_dirs(&args.vault_path, args.ephemeral_tor);
            eprintln!("Bootstrap Tor untuk ambil onion address (~30-60 dtk)…");
            match TorContext::launch(&cache_dir, &state_dir, "alter-room", &[]).await {
                Ok(ctx) => Some(ctx.onion_address.clone()),
                Err(e) => {
                    eprintln!("Tor gagal: {e} — invite jadi LAN-only.");
                    None
                }
            }
        } else {
            None
        };
        let bundle = load_or_create_vault(&args.vault_path)?;
        let keys = build_self_keys(&bundle, onion.as_deref());
        let fp_grouped = keys
            .fingerprint
            .as_bytes()
            .chunks(8)
            .map(|c| std::str::from_utf8(c).unwrap_or(""))
            .collect::<Vec<_>>()
            .join(" · ");
        let transport = if onion.is_some() { "LAN + Tor" } else { "LAN" };
        println!();
        println!("  ◆  —  secure · serverless · sovereign");
        println!("  ─────────────────────────────────────────────");
        println!();
        println!("  Invite code:");
        println!("  {}", keys.invite);
        println!();
        println!("  Fingerprint:  {fp_grouped}");
        println!("  Transport:    {transport}");
        println!("  Vault:        {}", args.vault_path.display());
        println!("  Versi:        v{}", alter::VERSION);
        println!();
        if onion.is_none() {
            println!("  (LAN-only — mode --offline. Tanpa --offline, invite menyertakan onion.)");
            println!();
        }
        return Ok(());
    }

    // Pra-muat kontak dari CLI (opsional) — tidak butuh unlock.
    let mut contact_list: Vec<Contact> = Vec::new();
    if let Some(code) = &args.add_invite {
        match contacts::decode_invite(code) {
            Ok(inv) => {
                let nickname = args
                    .add_name
                    .clone()
                    .unwrap_or_else(|| format!("peer-{}", &contacts::fingerprint(&inv.ed25519_pub)[..8]));
                contact_list.push(Contact {
                    nickname,
                    ed25519_pub: inv.ed25519_pub,
                    noise_pub: inv.noise_pub,
                    onion: inv.onion,
                    tor_client_auth_pub: inv.client_auth_pub,
                });
            }
            Err(_) => {
                eprintln!("Peringatan: invite code di --add tidak valid (format v1 tidak didukung), dilewati.");
            }
        }
    }

    // Bootstrap Tor CLIENT di LATAR BELAKANG (tidak memblok startup TUI).
    // Onion service TIDAK di-launch di sini — TUI melaunch-nya sekali setelah
    // vault unlock, langsung dengan restricted discovery keys yang benar.
    // (Pola lama launch-publik-lalu-restart menabrak lock file service sendiri.)
    let tor_rx = if online {
        let (cache_dir, state_dir) = tor_dirs(&args.vault_path, args.ephemeral_tor);
        let (tx, rx) = mpsc::unbounded_channel::<Result<BootstrappedTor, String>>();
        tokio::spawn(async move {
            let result = TorContext::bootstrap(&cache_dir, &state_dir)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(result);
        });
        Some(rx)
    } else {
        None
    };

    // Unlock/create vault terjadi DI DALAM TUI.
    let vault_exists = args.vault_path.exists();
    tui::run(
        args.vault_path,
        vault_exists,
        args.connect,
        args.lan_enabled,
        contact_list,
        tor_rx,
    )
    .await
}

fn main() {
    // CFG-1: fs-mistrust (arti) melindungi direktori state/cache Tor yang berisi
    // kunci privat onion service & client-auth. Model permission POSIX-nya tidak
    // berlaku di Windows (NTFS ACL) sehingga arti akan menolak berjalan — jadi
    // nonaktifkan HANYA di Windows. Di Unix biarkan AKTIF agar arti menuntut
    // ~/.alter/*-tstate mode 0700 (mencegah user lain membaca kunci onion).
    // WAJIB sebelum tokio runtime di-build (set_var tidak aman di multi-thread).
    #[cfg(windows)]
    if std::env::var_os("FS_MISTRUST_DISABLE_PERMISSIONS_CHECKS").is_none() {
        std::env::set_var("FS_MISTRUST_DISABLE_PERMISSIONS_CHECKS", "true");
    }

    let args = match Args::parse() {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("{msg}");
            std::process::exit(2);
        }
    };

    // MEM-2: nonaktifkan core dump (Unix) agar secret di RAM tak masuk core file.
    platform::disable_core_dumps();

    // SEC-09: set nama proses sebelum runtime dibuat (single-thread, aman).
    if let Some(ref name) = args.process_name {
        platform::set_process_name(name);
    }

    let rt = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("Gagal membuat runtime: {e}");
            std::process::exit(1);
        }
    };

    if let Err(e) = rt.block_on(real_main(args)) {
        eprintln!("Error: {e}");
        std::process::exit(1);
    }
}
