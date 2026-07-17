//! TUI layer (ratatui + crossterm).
//!
//! Alur layar:
//!   Splash  →  Unlock / Create  →  Init  →  Main (kontak + room + chat)

pub(crate) mod app;
pub(crate) mod auth;
pub(crate) mod chat;
mod clipboard;
pub(crate) mod contact;
pub(crate) mod pm;
pub(crate) mod types;
mod ui;

// Re-export untuk main.rs. `App` sengaja TIDAK direct-export (pub(crate)
// saja) — murni implementation detail internal tui, tidak dipakai main.rs.
pub use app::{ConnectKind, build_self_keys};

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use tokio::sync::mpsc;
use zeroize::Zeroize;

use crate::contacts::Contact;
use crate::error::Error;
use crate::session::{SessionCmd, SessionEvent};
use crate::transport::tor::{BootstrappedTor, TorContext};

use app::{refresh_invite, App};
use auth::{
    apply_create_result, apply_migrate_result, apply_unlock_result, handle_create_key, handle_init_key,
    handle_migrate_key, handle_unlock_key,
};
use chat::{handle_main_key, handle_session_event};
use contact::{inject_all_client_auth_keys, trigger_service_launch};
use pm::{handle_pm_add_key, handle_pm_main_key};
use types::{CreateComputed, FileTransferUiState, Notification, NotifLevel, Screen, UnlockComputed};

const SPLASH_TICKS: u64 = 12;

pub async fn run(
    vault_path: PathBuf,
    vault_exists: bool,
    connect_kind: ConnectKind,
    lan_enabled: bool,
    contacts: Vec<Contact>,
    mut tor_rx: Option<mpsc::UnboundedReceiver<Result<BootstrappedTor, String>>>,
) -> Result<(), Error> {
    // Channel untuk menerima hasil launch/relaunch onion service (SEC-13).
    let (restart_tx, mut restart_rx) =
        mpsc::unbounded_channel::<Result<Arc<TorContext>, String>>();

    let mut app = App::new(vault_path, vault_exists, connect_kind, lan_enabled, contacts, restart_tx);
    app.screen = Screen::Splash;

    if tor_rx.is_some() {
        app.tor_connecting = true;
        app.tor_connecting_start_tick = Some(app.tick_count);
        app.set_notif_info("Menyambung ke Tor di latar belakang (~30-60 dtk)…");
    }

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let (input_tx, mut input_rx) = mpsc::unbounded_channel::<KeyEvent>();
    spawn_input_thread(input_tx);

    let mut out_tx: Option<mpsc::UnboundedSender<SessionCmd>> = None;
    let mut ev_rx: Option<mpsc::UnboundedReceiver<SessionEvent>> = None;

    let mut tick = tokio::time::interval(Duration::from_millis(100));

    let result = loop {
        // FT-01: image preview via viuer — render di luar alternate screen.
        // Dipanggil sebelum draw() agar tidak terjadi race dengan ratatui buffer.
        if let Some(mut image_data) = app.pending_image_render.take() {
            let width = crossterm::terminal::size().map(|s| s.0).unwrap_or(80);
            let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen);
            {
                use std::io::Write as _;
                print!("\r\n  Gambar dari peer:\r\n\r\n");
                let _ = std::io::stdout().flush();
            }
            ui::image::render_image_inline(&image_data, width);
            image_data.zeroize(); // ZERO-5: wipe plaintext gambar setelah dirender
            {
                use std::io::Write as _;
                print!("\r\n\r\n  Tekan sembarang tombol untuk kembali...\r\n");
                let _ = std::io::stdout().flush();
            }
            // Tunggu satu key dari input thread (tetap raw mode, tidak perlu ganti)
            if input_rx.recv().await.is_none() {
                break Ok(());
            }
            let _ = execute!(io::stdout(), EnterAlternateScreen);
            let _ = terminal.clear();
            continue;
        }

        if let Err(e) = terminal.draw(|f| ui::render(f, &app)) {
            break Err(Error::from(e));
        }

        tokio::select! {
            maybe_key = input_rx.recv() => {
                match maybe_key {
                    Some(key) => {
                        if handle_key(&mut app, &mut out_tx, &mut ev_rx, key) {
                            break Ok(());
                        }
                    }
                    None => break Ok(()),
                }
            }
            maybe_ev = recv_session(&mut ev_rx) => {
                match maybe_ev {
                    Some(se) => handle_session_event(&mut app, se),
                    None => {
                        ev_rx = None;
                        out_tx = None;
                    }
                }
            }
            maybe_tor = recv_tor(&mut tor_rx) => {
                match maybe_tor {
                    Some(Ok(client)) => {
                        app.tor_client = Some(client);
                        // SEC-13: inject auth keys (client-level, tidak butuh service)
                        // lalu launch service dengan kunci yang benar — SEKALI, tanpa
                        // pola launch-publik-lalu-restart yang lama. No-op bila vault
                        // belum unlock; jalur unlock akan memanggil ulang.
                        inject_all_client_auth_keys(&app);
                        trigger_service_launch(&mut app);
                        if app.tor_service_pending {
                            app.set_notif_info("Tor terhubung — menyiapkan onion service…");
                        } else {
                            app.set_notif_info("Tor terhubung — onion service menunggu unlock vault.");
                        }
                    }
                    Some(Err(e)) => {
                        app.tor_connecting = false;
                        app.tor_connecting_start_tick = None;
                        app.set_notif_warn(format!("Tor gagal: {e}. Jalan mode LAN saja."));
                    }
                    None => {
                        app.tor_connecting = false;
                        app.tor_connecting_start_tick = None;
                    }
                }
                tor_rx = None;
            }
            maybe_restart = restart_rx.recv() => {
                if let Some(res) = maybe_restart {
                    app.tor_service_pending = false;
                    app.tor_restarting = false;
                    app.tor_connecting = false;
                    app.tor_connecting_start_tick = None;
                    match res {
                        Ok(new_ctx) => {
                            app.tor = Some(new_ctx);
                            refresh_invite(&mut app);
                            let n_restricted = app.contacts.iter().filter(|c| c.tor_client_auth_pub.is_some()).count();
                            if n_restricted > 0 {
                                app.set_notif_success(format!(
                                    "Online (LAN + Tor) — restricted discovery aktif ({n_restricted} kontak)."
                                ));
                            } else {
                                app.set_notif_success("Online (LAN + Tor).");
                            }
                        }
                        Err(e) => {
                            app.set_notif_warn(
                                format!("Onion service gagal: {e}. Tor tidak tersedia sesi ini — LAN tetap jalan.")
                            );
                        }
                    }
                }
            }
            maybe_unlock = recv_unlock(&mut app.unlock_rx) => {
                if let Some(computed) = maybe_unlock {
                    apply_unlock_result(&mut app, computed);
                }
            }
            maybe_create = recv_create(&mut app.create_rx) => {
                if let Some(computed) = maybe_create {
                    apply_create_result(&mut app, computed);
                }
            }
            maybe_migrate = recv_create(&mut app.migrate_rx) => {
                if let Some(computed) = maybe_migrate {
                    apply_migrate_result(&mut app, computed);
                }
            }
            _ = tick.tick() => {
                app.tick_count += 1;

                if app.screen == Screen::Splash {
                    app.splash_ticks += 1;
                    if app.splash_ticks >= SPLASH_TICKS {
                        let vault_exists = app.vault_path.exists();
                        app.screen = if vault_exists { Screen::Unlock } else { Screen::Create };
                    }
                }

                // M6: auto-hide password setelah 5 detik (50 tick × 100ms)
                if let Some(reveal_tick) = app.pm_reveal_tick {
                    if app.tick_count.saturating_sub(reveal_tick) >= 50 {
                        app.pm_reveal_tick = None;
                    }
                }

                // LEAK-2: auto-clear clipboard rahasia setelah timeout.
                clipboard::tick_autoclear(&mut app);

                if app.screen == Screen::Init {
                    let elapsed = app.tick_count.saturating_sub(app.init_start_tick);
                    app.init_step = match elapsed {
                        0..=2  => 1,
                        3..=5  => 2,
                        6..=8  => 3,
                        _      => 4,
                    };
                    if elapsed >= 14 {
                        if app.show_onboard_after_init {
                            app.screen = Screen::Onboard;
                        } else {
                            app.screen = Screen::Main;
                        }
                    }
                }

                if let Some(n) = &app.notification {
                    if let Some(dismiss_at) = n.dismiss_at {
                        if app.tick_count >= dismiss_at {
                            app.notification = None;
                        }
                    }
                }

                if let Some(armed_tick) = app.panic_armed_tick {
                    if app.tick_count.saturating_sub(armed_tick) > 30 {
                        app.panic_armed_tick = None;
                        if matches!(&app.notification, Some(n) if n.text.contains("PANIC")) {
                            app.notification = None;
                        }
                    }
                }

                // FT-01: deteksi Prompting → kirim file ke session task.
                // Data sudah ada di dalam enum Prompting (dibaca saat validasi, no TOCTOU).
                if matches!(&app.file_transfer, FileTransferUiState::Prompting(..)) {
                    let ft = std::mem::replace(&mut app.file_transfer, FileTransferUiState::None);
                    if let FileTransferUiState::Prompting(header, data) = ft {
                        let name = header.name.clone();
                        let total = header.total_bytes;
                        if let Some(tx) = &out_tx {
                            let _ = tx.send(SessionCmd::SendFile { header, data });
                            // sent=total: data sudah di-queue ke session task,
                            // FileSent event akan mengubah ke None saat selesai terkirim.
                            app.file_transfer = FileTransferUiState::Sending { name, total, sent: total };
                        }
                    }
                }
            }
        }
    };

    if app.should_panic_wipe {
        if let Some(h) = app.conn_task.take() {
            h.abort();
        }
        // LEAK-2: bersihkan clipboard tanpa syarat saat panic.
        clipboard::clear_owned(&mut app, true);
        app.tor = None;
        app.tor_client = None;
        app.keys = None; // SelfKeys: ZeroizeOnDrop
        // Passphrase buffers
        app.pass_input.zeroize();
        app.pass_confirm.zeroize();
        app.pm_pass_input.zeroize();
        app.pm_pass_confirm.zeroize();
        // PW-1: plaintext chat + input yang sebelumnya hanya .clear() (isi heap
        // tertinggal). Zeroize dulu baru clear.
        for line in &mut app.messages {
            line.text.zeroize();
        }
        app.messages.clear();
        app.input.zeroize();
        app.add_buffer.zeroize();
        app.rename_buffer.zeroize();
        app.replying_to.zeroize();
        app.send_file_buffer.zeroize();
        // PW-1: byte file/gambar plaintext yang sebelumnya TIDAK disentuh.
        match std::mem::replace(&mut app.file_transfer, FileTransferUiState::None) {
            FileTransferUiState::Prompting(_, mut d) => d.zeroize(),
            FileTransferUiState::ConfirmLarge(_, mut d) => d.zeroize(),
            FileTransferUiState::Received { mut data, .. } => data.zeroize(),
            _ => {}
        }
        if let Some(mut img) = app.pending_image_render.take() {
            img.zeroize();
        }
        // PM data — PmEntry ZeroizeOnDrop: .zeroize() menghapus semua field
        // termasuk backup codes (PW-3).
        app.pm_entries.zeroize();
        app.pm_master = None; // Zeroizing: ter-wipe saat drop
        app.pm_slot = None;
        app.pm_vault_bytes = None;
        // PM form buffers (termasuk backup codes yang sedang diketik)
        app.pm_add_password.zeroize();
        app.pm_add_service.zeroize();
        app.pm_add_username.zeroize();
        app.pm_add_code_input.zeroize();
        app.pm_add_codes.zeroize();
        app.pm_codes_input.zeroize();
        app.migration_bundle = None; // KeyBundle: ZeroizeOnDrop
        // PS (v0.7): presence = metadata sosial (kapan terakhir sesi dengan
        // siapa) — ikut disapu bersama buffer chat (PS-AC-03).
        app.presence.clear();
        app.current_peer_pub = None;
    }

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    result
}

async fn recv_session(
    ev_rx: &mut Option<mpsc::UnboundedReceiver<SessionEvent>>,
) -> Option<SessionEvent> {
    match ev_rx.as_mut() {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

async fn recv_unlock(
    rx: &mut Option<mpsc::UnboundedReceiver<UnlockComputed>>,
) -> Option<UnlockComputed> {
    match rx.as_mut() {
        Some(r) => r.recv().await,
        None => std::future::pending().await,
    }
}

async fn recv_create(
    rx: &mut Option<mpsc::UnboundedReceiver<CreateComputed>>,
) -> Option<CreateComputed> {
    match rx.as_mut() {
        Some(r) => r.recv().await,
        None => std::future::pending().await,
    }
}

async fn recv_tor(
    rx: &mut Option<mpsc::UnboundedReceiver<Result<BootstrappedTor, String>>>,
) -> Option<Result<BootstrappedTor, String>> {
    match rx.as_mut() {
        Some(r) => r.recv().await,
        None => std::future::pending().await,
    }
}

fn spawn_input_thread(tx: mpsc::UnboundedSender<KeyEvent>) {
    std::thread::spawn(move || loop {
        match event::read() {
            Ok(Event::Key(k)) if k.kind == KeyEventKind::Press => {
                if tx.send(k).is_err() {
                    break;
                }
            }
            Ok(_) => {}
            Err(_) => break,
        }
    });
}

fn handle_panic_hotkey(app: &mut App) -> bool {
    if let Some(armed_tick) = app.panic_armed_tick {
        if app.tick_count.saturating_sub(armed_tick) <= 30 {
            app.should_panic_wipe = true;
            return true;
        }
    }
    app.panic_armed_tick = Some(app.tick_count);
    app.notification = Some(Notification {
        level: NotifLevel::Error,
        text: "⚠ PANIC — tekan Ctrl+Shift+X lagi dalam 3 detik untuk wipe & exit.".into(),
        dismiss_at: None,
    });
    false
}

fn handle_key(
    app: &mut App,
    out_tx: &mut Option<mpsc::UnboundedSender<SessionCmd>>,
    ev_rx: &mut Option<mpsc::UnboundedReceiver<SessionEvent>>,
    key: KeyEvent,
) -> bool {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        return true;
    }

    // L-04: terima 'x'/'X' tanpa mensyaratkan SHIFT eksplisit — sebagian
    // terminal melaporkan Ctrl+Shift+X sebagai Char('x') lowercase + modifier
    // CONTROL+SHIFT, bukan Char('X') uppercase; hanya mencocokkan huruf besar
    // membuat hotkey panic gagal diam-diam di terminal semacam itu.
    if key.modifiers.contains(KeyModifiers::CONTROL)
        && matches!(key.code, KeyCode::Char('x') | KeyCode::Char('X'))
    {
        return handle_panic_hotkey(app);
    }

    match app.screen {
        Screen::Splash => {
            let vault_exists = app.vault_path.exists();
            app.screen = if vault_exists { Screen::Unlock } else { Screen::Create };
            false
        }
        Screen::Unlock => handle_unlock_key(app, key),
        Screen::Unlocking => false, // abaikan semua input saat KDF berjalan di background
        Screen::Create => handle_create_key(app, key),
        Screen::Creating => false, // abaikan semua input saat KDF+tulis vault berjalan di background
        Screen::Migrating => false, // idem, untuk migrasi vault v1/v2->v3
        Screen::Init => handle_init_key(app, key),
        Screen::Onboard => {
            app.screen = Screen::Main;
            false
        }
        Screen::Main => handle_main_key(app, out_tx, ev_rx, key),
        Screen::PmMain => handle_pm_main_key(app, key),
        Screen::PmAdd => handle_pm_add_key(app, key),
        Screen::Migrate => handle_migrate_key(app, key),
    }
}
