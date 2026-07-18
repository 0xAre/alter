//! Main screen key handler, connection management, messaging, session events.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tokio::sync::mpsc;
use zeroize::Zeroize;

use crate::contacts;
use crate::error::Error;
use crate::session::{self, SessionCmd, SessionEvent, SessionState};
use crate::session::file_transfer::CHUNK_SIZE;
use crate::transport::{self, LanMode};

use super::app::App;
use super::contact::{persist_contacts, copy_invite, trigger_service_launch};
use super::types::{ChatLine, FileTransferUiState, Mode, RoomPage, RoomState, Who};

pub(super) fn handle_main_key(
    app: &mut App,
    out_tx: &mut Option<mpsc::UnboundedSender<SessionCmd>>,
    ev_rx: &mut Option<mpsc::UnboundedReceiver<SessionEvent>>,
    key: KeyEvent,
) -> bool {
    // Urutan intercept (yang lebih atas menang):
    // halaman-tunggu → modal file → prompt buram → pilih-reply → cari → Mode.
    //
    // UX-06: halaman 2 "ruang tunggu" aktif — layar netral; SEMUA tombol mati
    // kecuali Tab/Esc untuk kembali ke chat. Paling atas supaya modal file
    // dkk. tidak bereaksi tak terlihat selagi halaman netral tampil.
    if app.mode == Mode::InRoom && app.room_page == RoomPage::Waiting {
        if matches!(key.code, KeyCode::Tab | KeyCode::Esc) {
            app.room_page = RoomPage::Chat;
            app.page_unread = 0;
        }
        return false;
    }
    // FT-01: intercept [s/l/t] saat modal "file diterima" aktif, apapun mode-nya.
    if matches!(&app.file_transfer, FileTransferUiState::Received { .. }) {
        return handle_received_file_key(app, out_tx, key);
    }
    // FT-AC-02: intercept [y/n] saat modal konfirmasi file besar (>100 MB) aktif.
    if matches!(&app.file_transfer, FileTransferUiState::ConfirmLarge(..)) {
        return handle_confirm_large_key(app, key);
    }
    // UX-05: intercept [L/B/Esc] saat prompt cakupan mode buram terbuka.
    if app.blur_prompt_open {
        return handle_blur_prompt_key(app, out_tx, key);
    }
    // Reply UX-02: mode "pilih pesan untuk dibalas" (Ctrl+R) aktif — intercept
    // semua input, hanya [↑/↓/Enter/Esc] yang berarti di sini.
    if let Some(idx) = app.select_reply_idx {
        return handle_select_reply_key(app, idx, key);
    }
    // UX-04: mode cari pesan (Ctrl+S) aktif — intercept semua input ke query.
    // Diletakkan SETELAH intercept pilih-reply: keduanya saling eksklusif,
    // yang lebih dulu aktif yang menang.
    if app.search_active {
        return handle_search_key(app, key);
    }

    match app.mode {
        Mode::Browsing => {
            if let Some(idx) = app.pending_delete {
                match key.code {
                    KeyCode::Char('y') | KeyCode::Char('Y') => delete_contact(app, idx),
                    _ => {
                        app.pending_delete = None;
                        app.set_notif_info("Hapus dibatalkan.");
                    }
                }
                return false;
            }
            match key.code {
                KeyCode::Char('q') | KeyCode::Esc => return true,
                KeyCode::Char('i') => app.show_invite = !app.show_invite,
                KeyCode::Char('c') => copy_invite(app),
                KeyCode::Char('a') => {
                    app.mode = Mode::AddContact;
                    app.add_buffer.clear();
                    app.notification = None;
                }
                KeyCode::Char('r') => {
                    if !app.contacts.is_empty() {
                        app.rename_buffer = app.contacts[app.selected].nickname.clone();
                        app.mode = Mode::RenameContact;
                    }
                }
                KeyCode::Char('d') => {
                    if app.contacts.is_empty() {
                        app.set_notif_info("Belum ada kontak untuk dihapus.");
                    } else {
                        app.pending_delete = Some(app.selected);
                    }
                }
                KeyCode::Up => {
                    if app.selected > 0 {
                        app.selected -= 1;
                    }
                }
                KeyCode::Down => {
                    if app.selected + 1 < app.contacts.len() {
                        app.selected += 1;
                    }
                }
                KeyCode::Enter => start_connection(app, out_tx, ev_rx),
                _ => {}
            }
        }

        Mode::AddContact => match key.code {
            KeyCode::Esc => {
                app.mode = Mode::Browsing;
                app.add_buffer.clear();
            }
            KeyCode::Backspace => { app.add_buffer.pop(); }
            KeyCode::Enter => add_contact_from_buffer(app),
            KeyCode::Char(c)
                if app.add_buffer.len() < 200 => { // invite code v2 = 128 chars base64
                    app.add_buffer.push(c);
                }
            _ => {}
        },

        Mode::RenameContact => match key.code {
            KeyCode::Esc => {
                app.mode = Mode::Browsing;
                app.rename_buffer.clear();
            }
            KeyCode::Backspace => { app.rename_buffer.pop(); }
            KeyCode::Enter => {
                let new_name = app.rename_buffer.trim().to_string();
                if !new_name.is_empty() && !app.contacts.is_empty() {
                    let old_name = app.contacts[app.selected].nickname.clone();
                    app.contacts[app.selected].nickname = new_name.clone();
                    persist_contacts(app);
                    app.set_notif_success(format!("[✓] '{old_name}' → '{new_name}'"));
                }
                app.mode = Mode::Browsing;
                app.rename_buffer.clear();
            }
            KeyCode::Char(c)
                if app.rename_buffer.len() < 64 => {
                    app.rename_buffer.push(c);
                }
            _ => {}
        },

        Mode::InRoom => {
            // FT-01: Ctrl+F buka modal kirim file
            if key.code == KeyCode::Char('f') && key.modifiers.contains(KeyModifiers::CONTROL) {
                if !app.peer_ft_capable {
                    app.set_notif_warn("[!] Peer belum mendukung file transfer.");
                } else if app.room == RoomState::Open {
                    if matches!(&app.file_transfer,
                        FileTransferUiState::Prompting(..)
                        | FileTransferUiState::ConfirmLarge(..)
                        | FileTransferUiState::Sending { .. }
                        | FileTransferUiState::Receiving { .. })
                    {
                        app.set_notif_warn("[!] Transfer sedang berlangsung.");
                    } else {
                        app.mode = Mode::SendFile;
                        app.send_file_buffer.clear();
                    }
                }
                return false;
            }
            // Reply UX-02: Ctrl+R buka mode pilih pesan — bisa memilih pesan
            // mana pun (milik sendiri maupun peer) di riwayat yang tampil.
            // Satu-satunya jalur reply: binding 'r' polos lama dihapus karena
            // menelan huruf 'r' pertama saat mengetik pesan berawalan "r".
            if key.code == KeyCode::Char('r') && key.modifiers.contains(KeyModifiers::CONTROL) {
                if app.room == RoomState::Open && app.replying_to.is_none() {
                    match (0..app.messages.len()).rev().find(|&i| is_selectable(&app.messages[i])) {
                        Some(last) => app.select_reply_idx = Some(last),
                        None => app.set_notif_info("[!] Belum ada pesan untuk dibalas."),
                    }
                }
                return false;
            }
            // UX-05: Ctrl+B toggle mode buram (pesan lama diredupkan).
            // Saat mengaktifkan, buka prompt cakupan [L] lokal / [B] berdua.
            if key.code == KeyCode::Char('b') && key.modifiers.contains(KeyModifiers::CONTROL) {
                if app.blur_enabled {
                    app.blur_enabled = false;
                    if app.blur_synced && app.room == RoomState::Open {
                        if let Some(tx) = out_tx.as_ref() {
                            let _ = tx.send(SessionCmd::Blur(false));
                        }
                    }
                    app.blur_synced = false;
                    push_chat_line(app, ChatLine::system("Mode buram dimatikan.".into()));
                } else {
                    app.blur_prompt_open = true;
                }
                return false;
            }
            // UX-04: Ctrl+S buka mode cari pesan. Sengaja tidak dibatasi
            // RoomState::Open — riwayat tetap bisa dicari setelah peer keluar.
            // Aman dari XOFF: raw mode crossterm mematikan flow control IXON,
            // jadi Ctrl+S benar-benar sampai sebagai key event.
            if key.code == KeyCode::Char('s') && key.modifiers.contains(KeyModifiers::CONTROL) {
                app.search_active = true;
                app.search_query.clear();
                app.search_matches.clear();
                app.search_cursor = 0;
                return false;
            }
            match key.code {
                KeyCode::Esc => {
                    if app.replying_to.take().is_some() {
                        // Batalkan reply tanpa keluar dari room
                    } else {
                        leave_room(app, out_tx, ev_rx);
                    }
                }
                KeyCode::Backspace => { app.input.pop(); }
                KeyCode::Enter => send_message(app, out_tx),
                // Scroll chat: PageUp / PageDown / End / Home
                KeyCode::PageUp => {
                    // Clamp ke max supaya scroll tidak "terdampar" jauh di atas riwayat.
                    app.chat_scroll =
                        (app.chat_scroll + SCROLL_STEP).min(max_scroll_rows(app));
                }
                KeyCode::PageDown => {
                    app.chat_scroll = app.chat_scroll.saturating_sub(SCROLL_STEP);
                    if app.chat_scroll == 0 {
                        app.unread_below = 0;
                    }
                }
                KeyCode::End => {
                    app.chat_scroll = 0;
                    app.unread_below = 0;
                }
                KeyCode::Home => {
                    app.chat_scroll = max_scroll_rows(app);
                }
                // UX-06: pindah ke halaman 2 (ruang tunggu netral).
                KeyCode::Tab => {
                    app.room_page = RoomPage::Waiting;
                }
                KeyCode::Char(c)
                    // Batas 512 karakter untuk pesan chat
                    if app.input.len() < MAX_INPUT_LEN => {
                        app.input.push(c);
                    }
                _ => {}
            }
        }

        Mode::SendFile => handle_send_file_key(app, key),
    }
    false
}

fn start_connection(
    app: &mut App,
    out_tx: &mut Option<mpsc::UnboundedSender<SessionCmd>>,
    ev_rx: &mut Option<mpsc::UnboundedReceiver<SessionEvent>>,
) {
    if app.contacts.is_empty() {
        app.set_notif_info("Belum ada kontak. Tekan 'a' untuk menambah.");
        return;
    }
    let keys = match &app.keys {
        Some(k) => k,
        None => return,
    };
    let contact = app.contacts[app.selected].clone();

    // NET-1: LAN opt-in default OFF. Kontak LAN-only (tanpa onion) tak bisa
    // dihubungi tanpa LAN aktif — beri pesan jelas alih-alih gagal senyap.
    if contact.onion.is_none() && !app.lan_enabled {
        app.set_notif_error("[!] Kontak LAN-only, tapi LAN nonaktif. Jalankan dengan --lan.");
        return;
    }

    // Kontak butuh Tor (punya onion) tapi onion service kita belum siap
    // (bootstrap/launch masih berjalan) — tanpa guard ini, establish() jatuh ke
    // jalur LAN-only tanpa timeout dan UI menggantung di "Menghubungkan…" selamanya.
    if contact.onion.is_some()
        && app.tor.is_none()
        && (app.tor_connecting || app.tor_restarting || app.tor_service_pending || app.tor_client.is_some())
    {
        app.set_notif_warn("[!] Tor belum siap — tunggu status ONLINE, lalu tekan Enter lagi.");
        return;
    }

    if let Some(h) = app.conn_task.take() {
        h.abort();
    }

    let (o_tx, o_rx) = mpsc::unbounded_channel::<SessionCmd>();
    let (e_tx, e_rx) = mpsc::unbounded_channel::<SessionEvent>();
    *out_tx = Some(o_tx);
    *ev_rx = Some(e_rx);

    app.mode = Mode::InRoom;
    app.room = RoomState::Connecting;
    // CX: mulai hitung elapsed & reset fase — status granular selama Connecting.
    app.connect_phase = None;
    app.connect_started_tick = Some(app.tick_count);
    // M10: reset state inferensi handshake dari percobaan sebelumnya.
    app.hs_tor_initiator = false;
    app.handshake_started_tick = None;
    // PS: identitas kontak room ini — kunci update presence pasca-handshake.
    app.current_peer_pub = Some(contact.ed25519_pub);
    app.peer_name = Some(contact.nickname.clone());
    app.messages.clear();
    // Indeks pencarian menunjuk ke riwayat yang baru saja dibuang.
    app.search_active = false;
    app.search_query.clear();
    app.search_matches.clear();
    app.search_cursor = 0;
    app.unread_below = 0;
    // Sesi baru = negosiasi ulang; mode buram mulai dari non-aktif.
    app.blur_enabled = false;
    app.blur_synced = false;
    app.blur_prompt_open = false;
    app.peer_blur_capable = false;
    app.room_page = RoomPage::Chat;
    app.page_unread = 0;

    let my_fp = keys.fingerprint.clone();
    let target_fp = contacts::fingerprint(&contact.ed25519_pub);
    let local_sk = keys.noise_sk;
    let peer_pk = contact.noise_pub;
    let onion = contact.onion.clone();
    let lan: LanMode = app.connect_kind.to_lan_mode(app.lan_enabled);
    let tor = app.tor.clone();
    // SEC-13: sertakan our_tor_auth_secret untuk inject ke arti keystore saat dial.
    let our_auth_secret = keys.tor_client_auth_secret;

    // CX: kanal progress dari establish() → forwarder kecil → SessionEvent.
    // Forwarder mati sendiri saat establish selesai (sender progress di-drop)
    // atau saat UI menutup room (e_tx penerima sudah tiada → send gagal).
    let (progress_tx, mut progress_rx) = mpsc::unbounded_channel::<transport::EstablishPhase>();
    let e_tx_progress = e_tx.clone();
    tokio::spawn(async move {
        while let Some(phase) = progress_rx.recv().await {
            if e_tx_progress.send(SessionEvent::ConnectProgress(phase)).is_err() {
                break;
            }
        }
    });

    let handle = tokio::spawn(async move {
        let _ = e_tx.send(SessionEvent::StateChanged(SessionState::Connecting));
        match transport::establish(
            &my_fp,
            &target_fp,
            lan,
            onion.as_deref(),
            tor.as_ref(),
            Some(our_auth_secret),
            Some(progress_tx),
        )
        .await
        {
            Ok((conn, role)) => {
                // M10: dial Tor sukses sebagai initiator = onion service peer
                // reachable = aplikasinya sedang berjalan. Kabari UI sebelum
                // handshake supaya presence & pesan tunggu punya konteks.
                let tor_initiator =
                    conn.is_tor() && role == crate::transport::Role::Initiator;
                let _ = e_tx.send(SessionEvent::TransportConnected { tor_initiator });

                // M10: hasil run_session tidak lagi dibuang — sebelumnya
                // handshake yang gagal membuat task mati diam-diam dan UI
                // macet di "Handshaking" tanpa penjelasan apa pun.
                match session::run_session(conn, role, local_sk, Some(peer_pk), o_rx, e_tx.clone())
                    .await
                {
                    Ok(()) => {}
                    Err(Error::HandshakeTimeout) => {
                        let _ = e_tx.send(SessionEvent::HandshakeNotAnswered);
                    }
                    Err(err) => {
                        let _ = e_tx.send(SessionEvent::Error(err.to_string()));
                    }
                }
            }
            Err(err) => {
                let _ = e_tx.send(SessionEvent::Error(err.to_string()));
            }
        }
    });
    app.conn_task = Some(handle);
}

fn add_contact_from_buffer(app: &mut App) {
    let line = app.add_buffer.trim().to_string();
    let mut parts = line.splitn(2, char::is_whitespace);
    let code = parts.next().unwrap_or("");
    let nick = parts.next().unwrap_or("").trim();

    match contacts::decode_invite(code) {
        Ok(inv) => {
            if let Some(keys) = &app.keys {
                if inv.ed25519_pub == keys.ed25519_pub {
                    app.set_notif_error("[!] Tidak bisa menambah diri sendiri sebagai kontak.");
                    return;
                }
            }
            let nickname = if nick.is_empty() {
                format!("peer-{}", &contacts::fingerprint(&inv.ed25519_pub)[..8])
            } else {
                nick.to_string()
            };
            let via = match (&inv.onion, &inv.client_auth_pub) {
                (Some(_), Some(_)) => "LAN+Tor (restricted discovery)",
                (Some(_), None) => "LAN+Tor",
                _ => "LAN",
            };
            let has_cap = inv.client_auth_pub.is_some();
            app.contacts.insert(
                0,
                crate::contacts::Contact {
                    nickname: nickname.clone(),
                    ed25519_pub: inv.ed25519_pub,
                    noise_pub: inv.noise_pub,
                    onion: inv.onion,
                    tor_client_auth_pub: inv.client_auth_pub,
                },
            );
            app.selected = 0;
            app.mode = Mode::Browsing;
            app.add_buffer.clear();
            persist_contacts(app);

            // SEC-13: bila kontak v2 (punya cap), relaunch service dengan semua kunci.
            if has_cap {
                trigger_service_launch(app);
            }

            app.set_notif_success(format!("[✓] Kontak '{nickname}' ditambahkan ({via})."));
        }
        Err(_) => {
            app.set_notif_error(
                "[!] Invite code tidak valid. (Format v1 tidak lagi didukung — minta invite baru.)",
            );
        }
    }
}

fn delete_contact(app: &mut App, idx: usize) {
    app.pending_delete = None;
    if idx >= app.contacts.len() {
        return;
    }
    let removed = app.contacts.remove(idx);
    if app.selected >= app.contacts.len() {
        app.selected = app.contacts.len().saturating_sub(1);
    }
    persist_contacts(app);
    app.set_notif_info(format!("Kontak '{}' dihapus.", removed.nickname));
}

fn send_message(app: &mut App, out_tx: &Option<mpsc::UnboundedSender<SessionCmd>>) {
    if app.room != RoomState::Open {
        return;
    }
    let text = std::mem::take(&mut app.input);
    if text.is_empty() {
        return;
    }
    // Sertakan kutipan reply jika ada
    let full_text = if let Some(quote) = app.replying_to.take() {
        format!("↩ \"{quote}\"\n{text}")
    } else {
        text
    };
    app.chat_scroll = 0; // scroll ke bawah setelah kirim
    app.unread_below = 0;
    if let Some(tx) = out_tx {
        if tx.send(SessionCmd::Text(full_text.clone())).is_ok() {
            push_chat_line(app, ChatLine::me(full_text));
        }
    }
}

fn leave_room(
    app: &mut App,
    out_tx: &mut Option<mpsc::UnboundedSender<SessionCmd>>,
    ev_rx: &mut Option<mpsc::UnboundedReceiver<SessionEvent>>,
) {
    // FT-AC-04: drop pengirim command dulu, JANGAN abort paksa. Session task
    // akan notice channel tertutup di iterasi select! berikutnya dan, bila ada
    // transfer aktif di arah manapun, kirim TYPE_CANCEL eksplisit ke peer
    // sebelum benar-benar selesai (lihat run_session, cabang `None`).
    // Sebelumnya h.abort() dipanggil duluan → task mati seketika, tidak pernah
    // sempat kirim notifikasi apa pun; peer cuma dapat sinyal generik PeerLeft
    // dari TCP close. JoinHandle di-drop (bukan di-abort) → task lama selesai
    // sendiri di background, dibatasi timeout internal ~2 detik bila socket macet.
    *out_tx = None;
    app.conn_task = None;
    *ev_rx = None;
    // PS: keluar dari sesi yang terbuka = kontak masih online barusan.
    // Dicatat SEBELUM room di-reset (guard butuh RoomState::Open).
    if app.room == RoomState::Open {
        app.touch_presence();
    }
    app.mode = Mode::Browsing;
    app.room = RoomState::None;
    app.connect_phase = None;
    app.connect_started_tick = None;
    app.handshake_started_tick = None;
    app.hs_tor_initiator = false;
    app.current_peer_pub = None;
    app.peer_name = None;
    app.input.clear();
    app.messages.clear();
    app.peer_ft_capable = false;
    app.file_transfer = FileTransferUiState::None;
    app.send_file_buffer.clear();
    app.chat_scroll = 0;
    app.unread_below = 0;
    app.replying_to = None;
    app.select_reply_idx = None;
    app.search_active = false;
    app.search_query.clear();
    app.search_matches.clear();
    app.search_cursor = 0;
    app.blur_enabled = false;
    app.blur_synced = false;
    app.blur_prompt_open = false;
    app.peer_blur_capable = false;
    app.room_page = RoomPage::Chat;
    app.page_unread = 0;
    app.set_notif_info("Keluar dari sesi. Riwayat dibuang.");
}

fn handle_send_file_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc => {
            app.mode = Mode::InRoom;
            app.send_file_buffer.clear();
        }
        KeyCode::Backspace => { app.send_file_buffer.pop(); }
        KeyCode::Enter => {
            let raw = app.send_file_buffer.trim().to_string();
            if raw.is_empty() { return; }
            match prepare_file_header(&raw) {
                Ok((header, data)) => {
                    let name = header.name.clone();
                    let total_bytes = header.total_bytes;
                    app.mode = Mode::InRoom;
                    app.send_file_buffer.clear();
                    if total_bytes > LARGE_FILE_WARN_LIMIT {
                        // FT-AC-02: file > 100 MB tidak langsung dikirim — tahan
                        // di modal konfirmasi eksplisit (warning, bukan hard block).
                        let mb = total_bytes / 1_048_576;
                        app.set_notif_warn(format!(
                            "[!] '{name}' ({mb} MB) — file besar, konfirmasi diperlukan."
                        ));
                        app.file_transfer = FileTransferUiState::ConfirmLarge(header, data);
                    } else {
                        app.file_transfer = FileTransferUiState::Prompting(header, data);
                        if total_bytes > INLINE_VIEW_LIMIT {
                            let mb = total_bytes / 1_048_576;
                            app.set_notif_warn(format!(
                                "↑ '{name}' ({mb} MB) — peer hanya bisa simpan, tidak bisa lihat inline."
                            ));
                        } else {
                            app.set_notif_info(format!("↑ '{name}' siap dikirim."));
                        }
                    }
                }
                Err(msg) => app.set_notif_error(msg),
            }
        }
        KeyCode::Char(c) => app.send_file_buffer.push(c),
        _ => {}
    }
}

/// Handler key [Y/N/Esc] untuk modal konfirmasi file besar (FT-AC-02, >100 MB).
/// [Y] lanjut ke `Prompting` (terkirim di tick berikutnya). [N]/[Esc] batal,
/// buffer plaintext di-zeroize.
fn handle_confirm_large_key(app: &mut App, key: KeyEvent) -> bool {
    match key.code {
        KeyCode::Char('y') | KeyCode::Char('Y') => {
            if let FileTransferUiState::ConfirmLarge(header, data) =
                std::mem::replace(&mut app.file_transfer, FileTransferUiState::None)
            {
                let name = header.name.clone();
                app.file_transfer = FileTransferUiState::Prompting(header, data);
                app.set_notif_info(format!("↑ '{name}' siap dikirim."));
            }
        }
        KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
            if let FileTransferUiState::ConfirmLarge(_, mut data) =
                std::mem::replace(&mut app.file_transfer, FileTransferUiState::None)
            {
                data.zeroize();
            }
            app.set_notif_info("Pengiriman file dibatalkan.");
        }
        _ => {}
    }
    false
}

/// Handler key [S/L/T/Esc] untuk modal "file diterima".
/// Dipanggil saat `app.file_transfer == Received` — intercept semua input.
fn handle_received_file_key(
    app: &mut App,
    out_tx: &mut Option<mpsc::UnboundedSender<SessionCmd>>,
    key: KeyEvent,
) -> bool {
    let is_image = match &app.file_transfer {
        FileTransferUiState::Received { is_image, .. } => *is_image,
        _ => return false,
    };

    // Guard modifier: Ctrl+S (cari) / Ctrl+huruf lain tidak boleh tak sengaja
    // memicu aksi simpan/lihat/tolak pada modal ini.
    let no_ctrl = !key.modifiers.contains(KeyModifiers::CONTROL);
    let handled = match key.code {
        KeyCode::Char('s') | KeyCode::Char('S') => no_ctrl,
        KeyCode::Char('l') | KeyCode::Char('L') if is_image => no_ctrl,
        KeyCode::Char('t') | KeyCode::Char('T') => no_ctrl,
        KeyCode::Esc => true,
        _ => false,
    };

    if !handled {
        return false;
    }

    let ft = std::mem::replace(&mut app.file_transfer, FileTransferUiState::None);
    if let FileTransferUiState::Received { name, mut data, .. } = ft {
        match key.code {
            KeyCode::Char('s') | KeyCode::Char('S') => {
                match save_received_file(&name, &data) {
                    Ok(path) => {
                        data.zeroize();
                        push_chat_line(app, ChatLine::system(format!(
                            "↓ [✓] '{name}' disimpan (⚠ plaintext di disk — hapus manual bila perlu anti-forensik)."
                        )));
                        app.set_notif_warn(format!("↓ Disimpan (jejak disk): {}", path.display()));
                    }
                    Err(e) => {
                        data.zeroize();
                        push_chat_line(app, ChatLine::system(format!("↓ Gagal simpan '{name}'.")));
                        app.set_notif_error(format!("[!] Gagal simpan: {e}"));
                    }
                }
            }
            KeyCode::Char('l') | KeyCode::Char('L') => {
                // Serahkan ke event loop utama (mod.rs) untuk render via viuer
                app.pending_image_render = Some(data);
                push_chat_line(app, ChatLine::system(format!("↓ Menampilkan '{name}' — tekan sembarang tombol untuk kembali.")));
            }
            _ => {
                data.zeroize();
                // FT-AC-09: beri tahu pengirim bahwa file yang sudah terkirim
                // penuh dibuang di sisi penerima — sebelumnya pengirim tidak
                // pernah tahu (transfer sudah selesai di layer protokol saat
                // modal [S/L/T] muncul, jadi ini notifikasi post-hoc, bukan
                // pembatalan transfer yang sedang berjalan).
                if let Some(tx) = out_tx.as_ref() {
                    let _ = tx.send(SessionCmd::RejectFile);
                }
                push_chat_line(app, ChatLine::system(format!("↓ Transfer '{name}' ditolak.")));
                app.set_notif_info("Transfer ditolak — data dihapus dari memori.");
            }
        }
    }
    false
}

// Batas ukuran file pengirim: 4 GB hard limit (PRD edge case), 10 MB threshold untuk opsi [L],
// 100 MB threshold untuk modal konfirmasi eksplisit (FT-AC-02 — warning, bukan hard block).
const MAX_SEND_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const INLINE_VIEW_LIMIT: u64 = 10 * 1024 * 1024;
const LARGE_FILE_WARN_LIMIT: u64 = 100 * 1024 * 1024;

// UX: batas panjang input chat dan jumlah pesan per scroll step.
const MAX_INPUT_LEN: usize = 512;
const SCROLL_STEP: usize = 5;

/// Handler key saat mode "pilih pesan untuk dibalas" aktif (Ctrl+R).
/// [↑/↓] pindah seleksi antar pesan (melewati System), [Enter] konfirmasi
/// jadi `replying_to`, [Esc] batal tanpa mengubah apa pun.
fn handle_select_reply_key(app: &mut App, idx: usize, key: KeyEvent) -> bool {
    match key.code {
        KeyCode::Esc => {
            app.select_reply_idx = None;
        }
        KeyCode::Up => {
            if let Some(prev) = (0..idx).rev().find(|&i| is_selectable(&app.messages[i])) {
                // Geser viewport mengikuti seleksi supaya pesan yang baru
                // disorot tetap terlihat walau berada di luar window saat ini.
                let (w, _) = app.chat_viewport.get();
                let delta: usize = app.messages[prev..idx]
                    .iter()
                    .map(|m| msg_visual_rows(m, w))
                    .sum();
                app.chat_scroll += delta;
                app.select_reply_idx = Some(prev);
            }
        }
        KeyCode::Down => {
            if let Some(next) = (idx + 1..app.messages.len()).find(|&i| is_selectable(&app.messages[i])) {
                let (w, _) = app.chat_viewport.get();
                let delta: usize = app.messages[idx..next]
                    .iter()
                    .map(|m| msg_visual_rows(m, w))
                    .sum();
                app.chat_scroll = app.chat_scroll.saturating_sub(delta);
                app.select_reply_idx = Some(next);
            }
        }
        KeyCode::Enter => {
            let raw = app.messages[idx].text.clone();
            let quote = if let Some((_q, actual)) = parse_reply_text(&raw) {
                actual.to_string()
            } else {
                raw
            };
            app.replying_to = Some(truncate_quote(&quote));
            app.select_reply_idx = None;
        }
        _ => {}
    }
    false
}

/// Pesan System tidak masuk akal untuk dibalas — lewati saat navigasi seleksi.
fn is_selectable(msg: &ChatLine) -> bool {
    !matches!(msg.who, Who::System)
}

// UX-04: batas panjang query pencarian.
const MAX_SEARCH_LEN: usize = 64;

// UX-05: jumlah pesan terbaru yang TETAP jelas saat mode buram aktif.
pub(in crate::tui) const BLUR_KEEP_RECENT: usize = 3;

/// Handler prompt cakupan mode buram (Ctrl+B saat non-aktif): [L] hanya
/// perangkat ini, [B] kedua sisi (kirim frame TYPE_BLUR ke peer), [Esc] batal.
fn handle_blur_prompt_key(
    app: &mut App,
    out_tx: &Option<mpsc::UnboundedSender<SessionCmd>>,
    key: KeyEvent,
) -> bool {
    match key.code {
        KeyCode::Char('l') | KeyCode::Char('L') => {
            app.blur_prompt_open = false;
            app.blur_enabled = true;
            app.blur_synced = false;
            push_chat_line(app, ChatLine::system("Mode buram aktif (hanya perangkat ini).".into()));
        }
        KeyCode::Char('b') | KeyCode::Char('B') => {
            app.blur_prompt_open = false;
            app.blur_enabled = true;
            if app.room == RoomState::Open && app.peer_blur_capable {
                app.blur_synced = true;
                if let Some(tx) = out_tx.as_ref() {
                    let _ = tx.send(SessionCmd::Blur(true));
                }
                push_chat_line(app, ChatLine::system("Mode buram aktif untuk kalian berdua.".into()));
            } else {
                // Peer lama (tanpa dukungan blur) atau sesi tak lagi terbuka —
                // fallback ke buram lokal saja, beri tahu eksplisit.
                app.blur_synced = false;
                app.set_notif_warn("[!] Peer belum mendukung mode buram — diaktifkan lokal saja.");
                push_chat_line(app, ChatLine::system("Mode buram aktif (hanya perangkat ini).".into()));
            }
        }
        KeyCode::Esc => {
            app.blur_prompt_open = false;
        }
        _ => {}
    }
    false
}

/// Handler key saat mode cari pesan (Ctrl+S) aktif: ketik/Backspace mengedit
/// query (match dihitung ulang live, lompat ke match terbaru), [↑/↓] pindah
/// ke match lebih lama/baru, [Enter/Esc] tutup (viewport dibiarkan di tempat).
fn handle_search_key(app: &mut App, key: KeyEvent) -> bool {
    match key.code {
        KeyCode::Esc | KeyCode::Enter => {
            app.search_active = false;
            app.search_query.clear();
            app.search_matches.clear();
            app.search_cursor = 0;
        }
        KeyCode::Backspace => {
            app.search_query.pop();
            recompute_search(app);
        }
        KeyCode::Up => {
            if app.search_cursor > 0 {
                app.search_cursor -= 1;
                if let Some(&idx) = app.search_matches.get(app.search_cursor) {
                    scroll_to_message(app, idx);
                }
            }
        }
        KeyCode::Down => {
            if app.search_cursor + 1 < app.search_matches.len() {
                app.search_cursor += 1;
                if let Some(&idx) = app.search_matches.get(app.search_cursor) {
                    scroll_to_message(app, idx);
                }
            }
        }
        KeyCode::Char(c) if app.search_query.len() < MAX_SEARCH_LEN => {
            app.search_query.push(c);
            recompute_search(app);
        }
        _ => {}
    }
    false
}

/// Hitung ulang daftar match (substring case-insensitive ASCII — cukup untuk
/// teks Indonesia/Inggris, dan menghindari jebakan byte-offset to_lowercase
/// Unicode) lalu lompat ke match paling baru.
fn recompute_search(app: &mut App) {
    let q = app.search_query.to_ascii_lowercase();
    app.search_matches.clear();
    app.search_cursor = 0;
    if q.is_empty() {
        return;
    }
    for (i, m) in app.messages.iter().enumerate() {
        if m.text.to_ascii_lowercase().contains(&q) {
            app.search_matches.push(i);
        }
    }
    if let Some(&last) = app.search_matches.last() {
        app.search_cursor = app.search_matches.len() - 1;
        scroll_to_message(app, last);
    }
}

/// Geser viewport (wrap-aware) seminimal mungkin supaya pesan `idx` masuk
/// window terlihat. Dipakai navigasi match pencarian.
fn scroll_to_message(app: &mut App, idx: usize) {
    let (w, h) = app.chat_viewport.get();
    let h = h as usize;
    if h == 0 || idx >= app.messages.len() {
        return; // viewport belum pernah dirender (mis. unit test)
    }
    let rows_below: usize = app.messages[idx + 1..]
        .iter()
        .map(|m| msg_visual_rows(m, w))
        .sum();
    let rows_self = msg_visual_rows(&app.messages[idx], w);
    // Margin 1 baris di kedua tepi: baris teratas window tertutup overlay
    // "↑ riwayat" dan baris terbawah bisa tertutup indikator "↓ pesan baru" —
    // tanpa margin, pesan target bisa mendarat persis di bawah overlay.
    if rows_below <= app.chat_scroll {
        // Target di/menyentuh tepi bawah window → geser turun.
        app.chat_scroll = rows_below.saturating_sub(1);
    } else if rows_below + rows_self + 1 > app.chat_scroll + h {
        // Target menyentuh/di atas tepi atas window → geser naik.
        app.chat_scroll = (rows_below + rows_self + 1).saturating_sub(h);
    }
    if app.chat_scroll == 0 {
        app.unread_below = 0;
    }
}

/// Jumlah baris visual satu pesan saat dirender pada lebar pane `width`,
/// MEMPERHITUNGKAN word-wrap — memakai `Paragraph::line_count` (algoritma
/// wrap yang sama persis dengan render), jadi hitungan tak pernah melenceng
/// dari yang benar-benar tergambar. `width == 0` (viewport belum pernah
/// dirender, mis. unit test) fallback ke heuristik lama: reply = 2, biasa = 1.
pub(super) fn msg_visual_rows(msg: &ChatLine, width: u16) -> usize {
    if width == 0 {
        return if parse_reply_text(&msg.text).is_some() { 2 } else { 1 };
    }
    ratatui::widgets::Paragraph::new(super::ui::render_chat_line_plain(msg))
        .wrap(ratatui::widgets::Wrap { trim: false })
        .line_count(width)
}

/// Batas scroll maksimum: total baris visual seluruh riwayat dikurangi tinggi
/// viewport. `chat_scroll` di atas nilai ini tidak menampilkan apa-apa lagi.
fn max_scroll_rows(app: &App) -> usize {
    let (w, h) = app.chat_viewport.get();
    let total: usize = app.messages.iter().map(|m| msg_visual_rows(m, w)).sum();
    total.saturating_sub(h as usize)
}

/// Satu-satunya jalur menambah baris chat (pengganti `app.messages.push`) —
/// menjaga posisi viewport: bila user sedang scroll ke atas, offset ditambah
/// setinggi pesan baru sehingga konten yang sedang dibaca TIDAK bergeser,
/// dan pesan non-Me dihitung untuk indikator "↓ N pesan baru".
pub(super) fn push_chat_line(app: &mut App, line: ChatLine) {
    if app.chat_scroll > 0 {
        let (w, _) = app.chat_viewport.get();
        app.chat_scroll += msg_visual_rows(&line, w);
        if !matches!(line.who, Who::Me) {
            app.unread_below += 1;
        }
    }
    // UX-06: hitung pesan masuk selagi user berada di halaman ruang tunggu.
    if app.room_page == RoomPage::Waiting && !matches!(line.who, Who::Me) {
        app.page_unread += 1;
    }
    app.messages.push(line);
}

/// Parse format reply: `↩ "quote"\nactual`. Mengembalikan (quote, actual) jika cocok.
pub(super) fn parse_reply_text(text: &str) -> Option<(&str, &str)> {
    let rest = text.strip_prefix("↩ \"")?;
    let (quote, tail) = rest.split_once("\"\n")?;
    Some((quote, tail))
}

/// Potong teks kutipan ke maks 60 karakter + ellipsis jika lebih panjang.
fn truncate_quote(text: &str) -> String {
    let text = text.lines().next().unwrap_or(text); // kutip hanya baris pertama
    if text.chars().count() > 60 {
        let truncated: String = text.chars().take(60).collect();
        format!("{truncated}…")
    } else {
        text.to_string()
    }
}

/// Baca file sekali, hitung semua metadata, kembalikan header + bytes asli.
/// Data di-return bersama header untuk mencegah TOCTOU: SHA-256 dan bytes yang
/// dikirim selalu dari pembacaan yang sama.
fn prepare_file_header(raw_path: &str) -> Result<(crate::session::file_transfer::FileHeader, Vec<u8>), String> {
    use sha2::{Digest, Sha256};

    let path = std::path::Path::new(raw_path);
    if !path.exists() {
        return Err(format!("[!] File tidak ditemukan: {raw_path}"));
    }

    let meta = std::fs::metadata(path)
        .map_err(|e| format!("[!] Tidak bisa baca metadata: {e}"))?;
    let total_bytes = meta.len();
    if total_bytes == 0 {
        return Err("[!] File kosong (0 byte) tidak bisa dikirim.".into());
    }
    if total_bytes > MAX_SEND_BYTES {
        let gb = total_bytes / 1_073_741_824;
        return Err(format!("[!] File terlalu besar: {gb} GB (maks 4 GB untuk FT-01)."));
    }

    let data = std::fs::read(path)
        .map_err(|e| format!("[!] Gagal membaca file: {e}"))?;

    let mime = infer::get(&data)
        .map(|k| k.mime_type().to_string())
        .unwrap_or_else(|| "application/octet-stream".to_string());

    let sha256 = hex::encode(Sha256::digest(&data));
    let chunk_count = data.len().div_ceil(CHUNK_SIZE) as u32;

    let name = path.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(raw_path)
        .to_string();

    let header = crate::session::file_transfer::FileHeader { name, mime, total_bytes, chunk_count, sha256 };
    Ok((header, data))
}

pub(super) fn handle_session_event(app: &mut App, se: SessionEvent) {
    match se {
        SessionEvent::StateChanged(state) => match state {
            SessionState::Connecting => { app.room = RoomState::Connecting; }
            SessionState::Handshaking => {
                app.room = RoomState::Handshaking;
                // CX: transport sudah tersambung — fase establish tak relevan lagi.
                app.connect_phase = None;
                // M10: mulai hitung durasi handshake (gate pesan tunggu).
                app.handshake_started_tick = Some(app.tick_count);
            }
            SessionState::Active => {
                app.room = RoomState::Open;
                app.connect_phase = None;
                app.connect_started_tick = None;
                app.handshake_started_tick = None;
                // PS: handshake sukses = kontak terbukti online barusan.
                app.touch_presence();
                push_chat_line(app, ChatLine::system("Sesi aman terbuka.".into()));
            }
            SessionState::Closed => {
                if app.room == RoomState::Open {
                    app.room = RoomState::Closed;
                    app.touch_presence();
                }
                app.file_transfer = FileTransferUiState::None;
                app.send_file_buffer.clear();
                app.peer_ft_capable = false;
                // Buram tetap sesuai pilihan lokal (riwayat masih di layar),
                // tapi status sinkron/prompt/capability peer sudah tak berlaku.
                app.peer_blur_capable = false;
                app.blur_synced = false;
                app.blur_prompt_open = false;
                app.replying_to = None;
                app.select_reply_idx = None;
                app.chat_scroll = 0;
                app.unread_below = 0;
            }
        },
        // CX (v0.7): fase establish hanya relevan selama Connecting — event yang
        // datang terlambat (race dengan transisi state) diabaikan diam-diam.
        SessionEvent::ConnectProgress(phase) => {
            if app.room == RoomState::Connecting {
                app.connect_phase = Some(phase);
            }
        }
        // M10: transport tersambung. Bila via Tor sebagai initiator, itu bukti
        // aplikasi peer sedang berjalan — catat presence "perangkat online"
        // SEKARANG (apa pun nasib handshake nanti).
        SessionEvent::TransportConnected { tor_initiator } => {
            app.hs_tor_initiator = tor_initiator;
            if tor_initiator {
                app.touch_presence_device();
            }
        }
        // M10: handshake tidak pernah dijawab — transport nyambung tapi peer
        // kemungkinan belum membuka room. Pesan spesifik, bukan error generik.
        SessionEvent::HandshakeNotAnswered => {
            let peer = app.peer_name.clone().unwrap_or_else(|| "peer".into());
            let (line, notif) = if app.hs_tor_initiator {
                (
                    format!(
                        "Perangkat {peer} online, tapi dia tidak membuka room dalam 2 menit. \
                         Minta dia tekan Enter di kontakmu, lalu coba lagi."
                    ),
                    format!("[i] {peer} online — belum membuka room. Coba lagi."),
                )
            } else {
                (
                    "Handshake tidak dijawab peer. Coba lagi.".to_string(),
                    "[!] Handshake tidak dijawab peer.".to_string(),
                )
            };
            app.room = RoomState::Closed;
            app.connect_phase = None;
            app.connect_started_tick = None;
            app.handshake_started_tick = None;
            app.file_transfer = FileTransferUiState::None;
            app.send_file_buffer.clear();
            app.peer_ft_capable = false;
            app.peer_blur_capable = false;
            app.blur_synced = false;
            app.blur_prompt_open = false;
            app.replying_to = None;
            app.select_reply_idx = None;
            app.chat_scroll = 0;
            app.unread_below = 0;
            if app.hs_tor_initiator {
                app.set_notif_warn(notif);
            } else {
                app.set_notif_error(notif);
            }
            push_chat_line(app, ChatLine::system(line));
        }
        SessionEvent::Message(text) => push_chat_line(app, ChatLine::peer(text)),
        SessionEvent::PeerLeft => {
            app.room = RoomState::PeerLeft;
            // PS: PeerLeft hanya dikirim dari active loop — sesi pernah terbuka.
            app.touch_presence();
            app.file_transfer = FileTransferUiState::None;
            app.send_file_buffer.clear();
            app.peer_ft_capable = false;
            app.peer_blur_capable = false;
            app.blur_synced = false;
            app.blur_prompt_open = false;
            app.replying_to = None;
            app.select_reply_idx = None;
            app.chat_scroll = 0;
            app.unread_below = 0;
            push_chat_line(app, ChatLine::system("Peer keluar dari sesi.".into()));
        }
        SessionEvent::Error(e) => {
            // PS: hanya bila sesi sempat terbuka (identitas sudah terverifikasi)
            // — error saat Connecting/Handshaking TIDAK menyentuh presence.
            if app.room == RoomState::Open {
                app.touch_presence();
            }
            app.room = RoomState::Closed;
            app.connect_phase = None;
            app.connect_started_tick = None;
            app.handshake_started_tick = None;
            app.file_transfer = FileTransferUiState::None;
            app.send_file_buffer.clear();
            app.peer_ft_capable = false;
            app.peer_blur_capable = false;
            app.blur_synced = false;
            app.blur_prompt_open = false;
            app.replying_to = None;
            app.select_reply_idx = None;
            app.chat_scroll = 0;
            app.unread_below = 0;
            app.set_notif_error(format!("Koneksi gagal: {e}"));
            push_chat_line(app, ChatLine::system(format!("Error: {e}")));
        }
        SessionEvent::PeerBlur(on) => {
            // UX-05: peer mengubah mode buram untuk kedua sisi.
            app.blur_enabled = on;
            app.blur_synced = on;
            if on {
                push_chat_line(app, ChatLine::system(
                    "Peer mengaktifkan mode buram untuk kalian berdua.".into(),
                ));
            } else {
                push_chat_line(app, ChatLine::system("Peer mematikan mode buram.".into()));
            }
        }
        SessionEvent::PeerCapable { file_transfer, blur } => {
            app.peer_ft_capable = file_transfer;
            app.peer_blur_capable = blur;
            if file_transfer {
                push_chat_line(app, ChatLine::system(
                    "Peer mendukung file transfer. [Ctrl+F] untuk kirim.".into(),
                ));
            } else {
                // FT-AC-08: notifikasi eksplisit dan proaktif — dipicu baik oleh
                // Capability nyata yang tak menyertakan file_transfer, MAUPUN
                // timeout negosiasi 5 detik di session task (peer protokol v1
                // yang tak pernah kirim Capability sama sekali).
                push_chat_line(app, ChatLine::system(
                    "Peer tidak mendukung file transfer (protokol lama). [Ctrl+F] dinonaktifkan.".into(),
                ));
            }
        }
        SessionEvent::FileProgress { name, received, total } => {
            if received == 0 {
                push_chat_line(app, ChatLine::system(format!("↓ Menerima '{name}'…")));
            }
            app.file_transfer = FileTransferUiState::Receiving { name, total, received };
        }
        SessionEvent::FileReceived { name, data } => {
            // Tidak auto-save: tunjukkan prompt [S/L/T] ke user terlebih dahulu.
            let mime = infer::get(&data)
                .map(|k| k.mime_type())
                .unwrap_or("application/octet-stream");
            let is_image = mime.starts_with("image/") && data.len() <= 10 * 1024 * 1024;
            push_chat_line(app, ChatLine::system(format!(
                "↓ File diterima: '{name}' — [S] Simpan ke disk (⚠ meninggalkan jejak)  {}[T] Tolak (wipe)",
                if is_image { "[L] Lihat (hanya RAM)  " } else { "" }
            )));
            app.file_transfer = FileTransferUiState::Received { name, data, is_image };
        }
        SessionEvent::FileError(e) => {
            // FT-AC-14: catatan permanen di riwayat chat, bukan cuma notif
            // transient — sebelumnya kegagalan/pembatalan transfer (SHA-256
            // mismatch, timeout, peer cancel) tidak meninggalkan jejak apa pun
            // di message history begitu notifikasi hilang.
            let name = match &app.file_transfer {
                FileTransferUiState::Sending { name, .. }
                | FileTransferUiState::Receiving { name, .. } => Some(name.clone()),
                _ => None,
            };
            app.file_transfer = FileTransferUiState::None;
            match name {
                Some(name) => push_chat_line(app, ChatLine::system(format!("✕ Transfer '{name}' gagal: {e}"))),
                None => push_chat_line(app, ChatLine::system(format!("✕ Transfer gagal: {e}"))),
            }
            app.set_notif_error(format!("[!] Transfer gagal: {e}"));
        }
        SessionEvent::FileRejectedDuplicate(e) => {
            // FT-AC-11: HANYA notifikasi — transfer yang sedang aktif (bila
            // ada) tidak disentuh sama sekali, ini murni soal header BARU yang
            // diabaikan oleh session task.
            app.set_notif_warn(format!("[!] {e}"));
        }
        SessionEvent::FileSent { name } => {
            app.file_transfer = FileTransferUiState::None;
            push_chat_line(app, ChatLine::system(format!("↑ File terkirim: '{name}'")));
        }
    }
}

fn get_vault_exports_dir() -> Result<std::path::PathBuf, String> {
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .map(std::path::PathBuf::from)
        .map_err(|_| "Tidak bisa menentukan direktori home (USERPROFILE/HOME tidak tersedia).".to_string())?;
    Ok(home.join("Documents").join("vault-exports"))
}

fn save_received_file(name: &str, data: &[u8]) -> Result<std::path::PathBuf, String> {
    // Sanitasi: cegah path traversal + karakter kontrol/NUL dari peer tidak terpercaya.
    let base = std::path::Path::new(name)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty())
        .unwrap_or("received_file");
    let safe_name: String = base
        .chars()
        .filter(|c| !c.is_control() && *c != '\0')
        .take(200)
        .collect();
    let safe_name = if safe_name.is_empty() { "received_file".to_string() } else { safe_name };

    // FT-AC-10: nanodetik (bukan detik) drastis mengurangi peluang tabrakan;
    // loop exists()+suffix di bawah menjamin TIDAK PERNAH overwrite walau
    // tabrakan tetap terjadi (mis. jam sistem non-monotonic).
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();

    let dir = get_vault_exports_dir()?;
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Gagal buat direktori: {e}"))?;

    let mut path = dir.join(format!("{ts}_{safe_name}"));
    let mut suffix = 1u32;
    while path.exists() {
        path = dir.join(format!("{ts}_{suffix}_{safe_name}"));
        suffix += 1;
    }

    std::fs::write(&path, data)
        .map_err(|e| format!("Gagal tulis file: {e}"))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::app::ConnectKind;
    use crossterm::event::KeyEvent;

    /// Bangun `App` minimal untuk test, siap di `Mode::InRoom` dengan sesi
    /// terbuka (`RoomState::Open`) — konstruktor tidak menulis apa pun ke
    /// disk, `vault_path` di sini hanya placeholder yang tidak pernah dibaca.
    fn test_app() -> App {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut app = App::new(
            std::path::PathBuf::from("test-vault"),
            false,
            ConnectKind::Auto,
            false,
            vec![],
            tx,
        );
        app.room = RoomState::Open;
        app.mode = Mode::InRoom;
        app
    }

    fn ctrl_r() -> KeyEvent {
        KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL)
    }

    fn ctrl(c: char) -> KeyEvent {
        KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL)
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn type_str(app: &mut App, s: &str) {
        for c in s.chars() {
            handle_main_key(app, &mut None, &mut None, key(KeyCode::Char(c)));
        }
    }

    /// Skenario 1: Ctrl+R saat `messages` kosong -> tidak ada pesan
    /// selectable sama sekali, jadi masuk notifikasi info dan mode pilih
    /// TIDAK aktif (`select_reply_idx` tetap None).
    #[test]
    fn ctrl_r_no_messages_shows_info_notif_and_stays_inactive() {
        let mut app = test_app();
        assert!(app.messages.is_empty());

        let exit = handle_main_key(&mut app, &mut None, &mut None, ctrl_r());

        assert!(!exit);
        assert_eq!(app.select_reply_idx, None);
        assert!(app.notification.is_some(), "harus ada notifikasi info saat tak ada pesan untuk dibalas");
    }

    /// Skenario 2: semua pesan adalah `Who::System` -> tidak ada yang
    /// selectable, perilaku harus identik dengan list kosong (skenario 1).
    #[test]
    fn ctrl_r_all_system_messages_shows_info_notif_and_stays_inactive() {
        let mut app = test_app();
        app.messages.push(ChatLine::system("Sesi aman terbuka.".into()));
        app.messages.push(ChatLine::system("Peer mendukung file transfer.".into()));

        handle_main_key(&mut app, &mut None, &mut None, ctrl_r());

        assert_eq!(app.select_reply_idx, None);
        assert!(app.notification.is_some());
    }

    /// Skenario 3: campuran pesan dengan System di posisi TERAKHIR -> seleksi
    /// awal harus loncat ke pesan non-System terakhir (index 1), BUKAN index
    /// literal terakhir (index 2, yang System).
    #[test]
    fn ctrl_r_selects_last_non_system_message_not_literal_last() {
        let mut app = test_app();
        app.messages.push(ChatLine::peer("halo".into()));       // idx 0
        app.messages.push(ChatLine::me("halo juga".into()));    // idx 1 <- harus ini
        app.messages.push(ChatLine::system("Peer keluar.".into())); // idx 2

        let exit = handle_main_key(&mut app, &mut None, &mut None, ctrl_r());

        assert!(!exit);
        assert_eq!(app.select_reply_idx, Some(1));
    }

    /// Skenario 11: Ctrl+R DITOLAK (tidak masuk mode pilih) bila
    /// `replying_to` sudah terisi sebelumnya — guard `replying_to.is_none()`.
    #[test]
    fn ctrl_r_rejected_when_already_replying() {
        let mut app = test_app();
        app.messages.push(ChatLine::peer("halo".into()));
        app.replying_to = Some("sedang membalas".into());

        handle_main_key(&mut app, &mut None, &mut None, ctrl_r());

        assert_eq!(app.select_reply_idx, None, "Ctrl+R tidak boleh aktifkan mode pilih saat sudah ada reply pending");
    }

    /// Skenario 4: navigasi Up dari tengah list harus MELEWATI pesan
    /// `Who::System` yang berada di antaranya, tidak berhenti di situ.
    #[test]
    fn select_reply_up_skips_system_messages() {
        let mut app = test_app();
        app.messages.push(ChatLine::peer("pesan A".into()));      // idx 0 <- target
        app.messages.push(ChatLine::system("notif sistem".into())); // idx 1 (skip)
        app.messages.push(ChatLine::me("pesan B".into()));        // idx 2 (mulai di sini)

        handle_select_reply_key(&mut app, 2, key(KeyCode::Up));

        assert_eq!(app.select_reply_idx, Some(0), "harus lompat ke idx 0, melewati System di idx 1");
    }

    /// Skenario 5: navigasi Up saat sudah di pesan paling awal yang
    /// selectable -> tidak ada perubahan apa pun (tidak panic, idx tetap).
    #[test]
    fn select_reply_up_at_first_selectable_is_noop() {
        let mut app = test_app();
        app.messages.push(ChatLine::peer("pesan pertama".into())); // idx 0
        app.messages.push(ChatLine::me("pesan kedua".into()));     // idx 1
        // Set idx SEBELUM memanggil handler — kalau tidak, assersi "tetap
        // None" lolos secara trivial (None memang nilai default test_app())
        // tanpa benar-benar membuktikan "idx yang sudah ada tidak tersentuh".
        app.select_reply_idx = Some(0);
        let scroll_before = app.chat_scroll;

        handle_select_reply_key(&mut app, 0, key(KeyCode::Up));

        assert_eq!(app.select_reply_idx, Some(0), "handler tidak boleh mengubah idx bila tak ada prev");
        assert_eq!(app.chat_scroll, scroll_before, "scroll tidak boleh berubah kalau tidak ada pesan sebelumnya");
    }

    /// Skenario 6: navigasi Down saat sudah di pesan paling akhir yang
    /// selectable -> tidak ada perubahan apa pun (tidak panic).
    #[test]
    fn select_reply_down_at_last_selectable_is_noop() {
        let mut app = test_app();
        app.messages.push(ChatLine::peer("pesan pertama".into())); // idx 0
        app.messages.push(ChatLine::me("pesan kedua".into()));     // idx 1
        // Sama alasan dengan test di atas: set idx dulu supaya assersi
        // benar-benar membuktikan idx TIDAK berubah, bukan sekadar tetap
        // di nilai default None.
        app.select_reply_idx = Some(1);
        let scroll_before = app.chat_scroll;

        handle_select_reply_key(&mut app, 1, key(KeyCode::Down));

        assert_eq!(app.select_reply_idx, Some(1), "handler tidak boleh mengubah idx bila tak ada next");
        assert_eq!(app.chat_scroll, scroll_before);
    }

    /// Skenario 7 (arah Up): chat_scroll harus BERTAMBAH sesuai `visual_lines`
    /// saat melewati pesan reply (2 baris) — beda dari pesan biasa (1 baris).
    /// Delta dihitung dari `messages[prev..idx]` — pesan pada slice ini adalah
    /// `prev` itu sendiri (idx == prev + 1 pada kasus tanpa System di antara),
    /// jadi delta = visual_lines(messages[prev]).
    #[test]
    fn select_reply_up_adds_scroll_by_visual_lines_of_reply_message() {
        let mut app = test_app();
        app.messages.push(ChatLine::peer("target".into()));                // idx 0
        app.messages.push(ChatLine::me("↩ \"quote\"\nisi balasan".into())); // idx 1, prev dari idx 2, 2 baris
        app.messages.push(ChatLine::peer("mulai di sini".into()));         // idx 2 <- start
        app.chat_scroll = 0;

        handle_select_reply_key(&mut app, 2, key(KeyCode::Up));

        assert_eq!(app.select_reply_idx, Some(1), "prev selectable dari idx 2 adalah idx 1");
        assert_eq!(app.chat_scroll, 2, "delta = visual_lines(messages[1]) = 2 karena idx 1 adalah pesan reply");
    }

    /// Skenario 7 (arah Down): chat_scroll harus BERKURANG (saturating_sub)
    /// sesuai visual_lines pesan biasa (1 baris) yang dilewati.
    #[test]
    fn select_reply_down_subtracts_scroll_by_visual_lines_of_plain_message() {
        let mut app = test_app();
        app.messages.push(ChatLine::peer("pesan biasa".into())); // idx 0, 1 baris
        app.messages.push(ChatLine::me("pesan lain".into()));    // idx 1
        app.chat_scroll = 5;

        handle_select_reply_key(&mut app, 0, key(KeyCode::Down));

        assert_eq!(app.select_reply_idx, Some(1));
        assert_eq!(app.chat_scroll, 4, "delta 1 baris (pesan biasa di idx 0) dikurangi dari scroll awal 5");
    }

    /// saturating_sub harus mencegah underflow saat chat_scroll sudah 0 dan
    /// delta yang dikurangi lebih besar (mis. melewati pesan reply 2 baris).
    #[test]
    fn select_reply_down_scroll_saturates_at_zero() {
        let mut app = test_app();
        app.messages.push(ChatLine::peer("↩ \"quote\"\nisi".into())); // idx 0, 2 baris
        app.messages.push(ChatLine::me("lainnya".into()));            // idx 1
        app.chat_scroll = 0;

        handle_select_reply_key(&mut app, 0, key(KeyCode::Down));

        assert_eq!(app.chat_scroll, 0, "tidak boleh underflow, harus mentok di 0");
    }

    /// Skenario 8: Enter pada pesan biasa -> replying_to terisi (di-truncate
    /// via truncate_quote) dan select_reply_idx kembali None.
    #[test]
    fn select_reply_enter_on_plain_message_sets_replying_to() {
        let mut app = test_app();
        app.messages.push(ChatLine::peer("halo dunia".into())); // idx 0

        handle_select_reply_key(&mut app, 0, key(KeyCode::Enter));

        assert_eq!(app.replying_to, Some("halo dunia".to_string()));
        assert_eq!(app.select_reply_idx, None);
    }

    /// Skenario 9: Enter pada pesan yang ITU SENDIRI sebuah reply -> hasil
    /// replying_to harus berisi bagian `actual` SAJA, bukan raw mentah dengan
    /// prefix kutipan lama (`↩ "..."\n`).
    #[test]
    fn select_reply_enter_on_reply_message_uses_actual_part_only() {
        let mut app = test_app();
        app.messages.push(ChatLine::peer("↩ \"quote lama\"\nbalasan aktual".into())); // idx 0

        handle_select_reply_key(&mut app, 0, key(KeyCode::Enter));

        assert_eq!(app.replying_to, Some("balasan aktual".to_string()));
        assert!(
            !app.replying_to.as_ref().unwrap().contains("quote lama"),
            "tidak boleh membawa prefix kutipan lama dari pesan yang dipilih"
        );
    }

    /// Enter pada pesan panjang harus lewat truncate_quote (maks 60 char + …).
    #[test]
    fn select_reply_enter_truncates_long_message() {
        let mut app = test_app();
        let long_text = "x".repeat(100);
        app.messages.push(ChatLine::peer(long_text));

        handle_select_reply_key(&mut app, 0, key(KeyCode::Enter));

        let result = app.replying_to.unwrap();
        assert_eq!(result.chars().count(), 61, "60 char + 1 karakter ellipsis");
        assert!(result.ends_with('…'));
    }

    /// Skenario 10: Esc keluar dari mode pilih (select_reply_idx -> None)
    /// TANPA menyentuh replying_to sama sekali — nilai sebelumnya (termasuk
    /// None) harus tetap identik setelah Esc.
    #[test]
    fn select_reply_esc_clears_selection_without_touching_replying_to() {
        let mut app = test_app();
        app.messages.push(ChatLine::peer("halo".into()));
        app.replying_to = None;

        handle_select_reply_key(&mut app, 0, key(KeyCode::Esc));

        assert_eq!(app.select_reply_idx, None);
        assert_eq!(app.replying_to, None, "Esc tidak boleh mengubah replying_to yang sudah None");
    }

    /// Variasi skenario 10 dengan replying_to yang SUDAH terisi sebelumnya —
    /// memverifikasi Esc benar-benar tidak menyentuhnya (bukan cuma "masih
    /// None karena kebetulan belum diisi").
    #[test]
    fn select_reply_esc_preserves_existing_replying_to() {
        let mut app = test_app();
        app.messages.push(ChatLine::peer("halo".into()));
        app.replying_to = Some("reply yang sudah ada".into());

        handle_select_reply_key(&mut app, 0, key(KeyCode::Esc));

        assert_eq!(app.select_reply_idx, None);
        assert_eq!(app.replying_to, Some("reply yang sudah ada".to_string()));
    }

    /// Key lain (mis. karakter biasa) saat mode pilih aktif harus no-op:
    /// select_reply_idx dan replying_to tidak berubah sama sekali. Field
    /// `select_reply_idx` diset manual di sini karena `handle_select_reply_key`
    /// sendiri tidak membacanya — ini mereplikasi state yang dijaga caller
    /// (`handle_main_key`) supaya assert di bawah bermakna (bukan cuma None
    /// yang kebetulan belum diisi).
    #[test]
    fn select_reply_other_key_is_noop() {
        let mut app = test_app();
        app.messages.push(ChatLine::peer("halo".into()));
        app.messages.push(ChatLine::me("dunia".into()));
        app.select_reply_idx = Some(0);
        app.replying_to = None;

        handle_select_reply_key(&mut app, 0, key(KeyCode::Char('z')));

        assert_eq!(app.select_reply_idx, Some(0), "no-op: idx tidak berubah");
        assert_eq!(app.replying_to, None);
    }

    /// Integrasi: setelah Ctrl+R mengaktifkan mode pilih, `handle_main_key`
    /// harus mencegat SEMUA tombol berikutnya (termasuk Enter) ke
    /// `handle_select_reply_key` — diverifikasi lewat efek Enter (set
    /// replying_to) yang hanya mungkin terjadi lewat jalur intercept itu.
    #[test]
    fn handle_main_key_routes_to_select_reply_when_active() {
        let mut app = test_app();
        app.messages.push(ChatLine::peer("pesan satu".into()));

        handle_main_key(&mut app, &mut None, &mut None, ctrl_r());
        assert_eq!(app.select_reply_idx, Some(0));

        handle_main_key(&mut app, &mut None, &mut None, key(KeyCode::Enter));

        assert_eq!(app.replying_to, Some("pesan satu".to_string()));
        assert_eq!(app.select_reply_idx, None);
    }

    /// UX (poin 2): 'r' polos dengan input kosong kini MENGETIK huruf 'r'
    /// biasa — binding reply lama yang menelan huruf pertama sudah dihapus.
    #[test]
    fn plain_r_types_normally_even_with_empty_input() {
        let mut app = test_app();
        app.messages.push(ChatLine::peer("halo".into()));

        type_str(&mut app, "rrr aman");

        assert_eq!(app.input, "rrr aman");
        assert_eq!(app.replying_to, None, "'r' polos tidak boleh memicu reply");
    }

    /// UX (poin 1): msg_visual_rows menghitung wrap — pesan 100 char pada
    /// lebar 40 kolom pasti butuh ≥ 3 baris visual; fallback width==0 tetap 1.
    #[test]
    fn msg_visual_rows_accounts_for_wrapping() {
        let msg = ChatLine::peer("x".repeat(100));
        assert!(msg_visual_rows(&msg, 40) >= 3, "100 char @ 40 kolom harus ≥ 3 baris");
        assert_eq!(msg_visual_rows(&msg, 0), 1, "width 0 = fallback heuristik lama");
        let reply = ChatLine::peer("↩ \"quote\"\nisi".into());
        assert_eq!(msg_visual_rows(&reply, 0), 2);
    }

    /// UX (poin 1): pesan masuk saat user sedang scroll ke atas TIDAK
    /// menggeser viewport — chat_scroll bertambah setinggi pesan baru dan
    /// pesan non-Me dihitung sebagai unread. End mengembalikan semuanya.
    #[test]
    fn push_while_scrolled_up_anchors_viewport_and_counts_unread() {
        let mut app = test_app();
        app.chat_viewport.set((40, 10));
        for i in 0..20 {
            app.messages.push(ChatLine::peer(format!("pesan {i}")));
        }
        app.chat_scroll = 5;

        push_chat_line(&mut app, ChatLine::peer("x".repeat(100)));

        assert!(app.chat_scroll >= 5 + 3, "scroll harus bertambah setinggi pesan baru (wrap-aware)");
        assert_eq!(app.unread_below, 1);

        handle_main_key(&mut app, &mut None, &mut None, key(KeyCode::End));
        assert_eq!(app.chat_scroll, 0);
        assert_eq!(app.unread_below, 0);
    }

    /// UX (poin 1): saat ter-pin di bawah (chat_scroll == 0), pesan masuk
    /// TIDAK mengubah scroll — viewport tetap menampilkan yang terbaru.
    #[test]
    fn push_while_pinned_bottom_keeps_scroll_zero() {
        let mut app = test_app();
        app.chat_viewport.set((40, 10));
        push_chat_line(&mut app, ChatLine::peer("halo".into()));
        assert_eq!(app.chat_scroll, 0);
        assert_eq!(app.unread_below, 0, "di posisi bawah tidak ada unread");
    }

    /// UX (poin 4): Ctrl+S membuka mode cari; ketikan mengedit query dan
    /// match dihitung live; [↑] mundur ke match lebih lama; [Esc] menutup
    /// dan membersihkan state.
    #[test]
    fn search_finds_matches_navigates_and_closes() {
        let mut app = test_app();
        app.messages.push(ChatLine::peer("rapat besok pagi".into()));  // idx 0
        app.messages.push(ChatLine::me("oke siap".into()));            // idx 1
        app.messages.push(ChatLine::peer("jangan lupa RAPAT".into())); // idx 2

        handle_main_key(&mut app, &mut None, &mut None, ctrl('s'));
        assert!(app.search_active);

        type_str(&mut app, "rapat");
        assert_eq!(app.search_matches, vec![0, 2], "case-insensitive, dua match");
        assert_eq!(app.search_cursor, 1, "mulai dari match terbaru");

        handle_main_key(&mut app, &mut None, &mut None, key(KeyCode::Up));
        assert_eq!(app.search_cursor, 0, "↑ pindah ke match lebih lama");

        // Ketikan saat mode cari TIDAK bocor ke input chat.
        assert_eq!(app.input, "");

        handle_main_key(&mut app, &mut None, &mut None, key(KeyCode::Esc));
        assert!(!app.search_active);
        assert!(app.search_query.is_empty());
        assert!(app.search_matches.is_empty());
    }

    /// UX (poin 5): alur prompt cakupan buram — [L] aktif lokal;
    /// Ctrl+B kedua mematikan; [Esc] menutup prompt tanpa mengaktifkan.
    #[test]
    fn blur_prompt_local_toggle_and_cancel() {
        let mut app = test_app();

        handle_main_key(&mut app, &mut None, &mut None, ctrl('b'));
        assert!(app.blur_prompt_open, "Ctrl+B saat non-aktif membuka prompt");
        assert!(!app.blur_enabled);

        handle_main_key(&mut app, &mut None, &mut None, key(KeyCode::Char('l')));
        assert!(!app.blur_prompt_open);
        assert!(app.blur_enabled);
        assert!(!app.blur_synced, "[L] = lokal saja, tanpa sinkron peer");

        handle_main_key(&mut app, &mut None, &mut None, ctrl('b'));
        assert!(!app.blur_enabled, "Ctrl+B saat aktif mematikan");

        handle_main_key(&mut app, &mut None, &mut None, ctrl('b'));
        handle_main_key(&mut app, &mut None, &mut None, key(KeyCode::Esc));
        assert!(!app.blur_prompt_open);
        assert!(!app.blur_enabled, "Esc membatalkan tanpa mengaktifkan");
    }

    /// UX (poin 5): [B] dengan peer yang mendukung → sinkron (kirim
    /// SessionCmd::Blur(true)); tanpa dukungan peer → fallback lokal.
    #[test]
    fn blur_prompt_both_syncs_or_falls_back() {
        // Peer mendukung: cmd Blur(true) terkirim, blur_synced = true.
        let mut app = test_app();
        app.peer_blur_capable = true;
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<SessionCmd>();
        let mut out_tx = Some(tx);
        handle_main_key(&mut app, &mut out_tx, &mut None, ctrl('b'));
        handle_main_key(&mut app, &mut out_tx, &mut None, key(KeyCode::Char('b')));
        assert!(app.blur_enabled && app.blur_synced);
        assert!(matches!(rx.try_recv(), Ok(SessionCmd::Blur(true))));

        // Peer tidak mendukung: fallback lokal + notifikasi.
        let mut app2 = test_app();
        assert!(!app2.peer_blur_capable);
        handle_main_key(&mut app2, &mut None, &mut None, ctrl('b'));
        handle_main_key(&mut app2, &mut None, &mut None, key(KeyCode::Char('b')));
        assert!(app2.blur_enabled);
        assert!(!app2.blur_synced, "tanpa dukungan peer harus fallback lokal");
        assert!(app2.notification.is_some());
    }

    /// UX (poin 5): event PeerBlur dari peer mengaktifkan/mematikan buram
    /// tersinkron di sisi ini + meninggalkan jejak system line.
    #[test]
    fn peer_blur_event_applies_and_logs() {
        let mut app = test_app();
        handle_session_event(&mut app, SessionEvent::PeerBlur(true));
        assert!(app.blur_enabled && app.blur_synced);
        handle_session_event(&mut app, SessionEvent::PeerBlur(false));
        assert!(!app.blur_enabled && !app.blur_synced);
        assert_eq!(app.messages.len(), 2, "dua system line (aktif + mati)");
    }

    /// UX (poin 6): Tab pindah ke halaman tunggu; semua tombol lain mati di
    /// sana; pesan masuk menambah page_unread; Tab kembali me-reset-nya.
    #[test]
    fn waiting_page_tab_roundtrip_and_unread() {
        let mut app = test_app();

        handle_main_key(&mut app, &mut None, &mut None, key(KeyCode::Tab));
        assert_eq!(app.room_page, RoomPage::Waiting);

        // Tombol lain tidak melakukan apa pun (mengetik pun mati).
        handle_main_key(&mut app, &mut None, &mut None, key(KeyCode::Char('x')));
        assert_eq!(app.input, "");
        assert_eq!(app.room_page, RoomPage::Waiting);

        // Pesan masuk selagi di halaman tunggu → indikator unread.
        handle_session_event(&mut app, SessionEvent::Message("halo".into()));
        assert_eq!(app.page_unread, 1);

        handle_main_key(&mut app, &mut None, &mut None, key(KeyCode::Tab));
        assert_eq!(app.room_page, RoomPage::Chat);
        assert_eq!(app.page_unread, 0, "kembali ke chat me-reset unread halaman");
    }

    /// UX (poin 6): Esc di halaman tunggu KEMBALI ke chat, tidak keluar sesi.
    #[test]
    fn waiting_page_esc_returns_to_chat_not_leave() {
        let mut app = test_app();
        handle_main_key(&mut app, &mut None, &mut None, key(KeyCode::Tab));
        handle_main_key(&mut app, &mut None, &mut None, key(KeyCode::Esc));
        assert_eq!(app.room_page, RoomPage::Chat);
        assert_eq!(app.room, RoomState::Open, "Esc di halaman 2 tidak boleh menutup sesi");
        assert_eq!(app.mode, Mode::InRoom);
    }

    /// FT-AC-07: nama file dari peer TIDAK TERPERCAYA yang mengandung path
    /// traversal harus di-strip ke basename saja — file akhir wajib berada
    /// tepat di dalam `get_vault_exports_dir()`, tidak pernah keluar.
    #[test]
    fn save_received_file_strips_path_traversal() {
        let dir = get_vault_exports_dir().unwrap();

        let cases = ["../../etc/passwd", "../../../secret.txt", "a/b/c/evil.sh"];
        for name in cases {
            let path = save_received_file(name, b"isi").unwrap();
            assert_eq!(
                path.parent().unwrap(),
                dir,
                "file untuk input {name:?} harus tetap di dalam vault-exports, dapat: {path:?}"
            );
            assert!(
                !path.to_string_lossy().contains(".."),
                "path hasil tidak boleh mengandung '..' — dapat: {path:?}"
            );
            std::fs::remove_file(&path).ok();
        }
    }

    /// Nama kosong atau hanya terdiri dari komponen traversal (mis. "..")
    /// harus fallback ke nama generik, bukan gagal atau menghasilkan nama aneh.
    #[test]
    fn save_received_file_empty_or_dotdot_name_falls_back() {
        let dir = get_vault_exports_dir().unwrap();
        for name in ["", "..", "."] {
            let path = save_received_file(name, b"x").unwrap();
            assert_eq!(path.parent().unwrap(), dir);
            assert!(
                path.file_name().unwrap().to_string_lossy().ends_with("received_file"),
                "nama edge-case {name:?} harus fallback ke 'received_file', dapat: {path:?}"
            );
            std::fs::remove_file(&path).ok();
        }
    }

    /// Karakter kontrol/NUL harus difilter, dan panjang nama dibatasi 200 char.
    #[test]
    fn save_received_file_strips_control_chars_and_limits_length() {
        let dir = get_vault_exports_dir().unwrap();
        let name = format!("evil\0\x01name{}", "x".repeat(300));
        let path = save_received_file(&name, b"x").unwrap();
        assert_eq!(path.parent().unwrap(), dir);
        let fname = path.file_name().unwrap().to_string_lossy().to_string();
        assert!(!fname.contains('\0') && !fname.contains('\x01'));
        std::fs::remove_file(&path).ok();
    }
}
