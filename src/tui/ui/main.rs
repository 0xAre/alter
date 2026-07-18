//! Rendering: main screen — header, contacts, chat panel, idle panel.

use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, Paragraph, Wrap};
use ratatui::Frame;

use super::theme::{
    ACCENT, DIM, ERROR, HEADER_MOTIF, SPINNER, SPINNER_LEN, SUCCESS, TEXT, WARNING,
};
use super::helpers::{
    centered_rect_abs, d, footer_hint, format_fingerprint, format_fingerprint_short, k,
    render_footer, truncate_nick,
};
use super::modals::{
    render_add_contact_modal, render_blur_scope_modal, render_confirm_large_modal,
    render_delete_confirm, render_file_received_modal, render_invite_popup,
    render_rename_contact_modal, render_send_file_modal,
};
use super::super::app::App;
use super::super::types::{FileTransferUiState, Mode, NotifLevel, RoomPage, RoomState, Who};
use super::super::chat::{parse_reply_text, BLUR_KEEP_RECENT};
use crate::transport::EstablishPhase;

/// CX (v0.7): label pendek fase koneksi untuk status header (ruang sempit).
fn connect_phase_short(phase: Option<EstablishPhase>) -> String {
    match phase {
        Some(EstablishPhase::LanSearching) => "LAN…".into(),
        Some(EstablishPhase::TorDialing { attempt }) => format!("Tor #{attempt}"),
        Some(EstablishPhase::TorWaitingPeer) => "menunggu peer".into(),
        None => "menghubungkan".into(),
    }
}

/// CX (v0.7): kalimat penuh fase koneksi untuk area chat (ruang lega).
fn connect_phase_long(phase: Option<EstablishPhase>) -> String {
    match phase {
        Some(EstablishPhase::LanSearching) => "Mencari peer via LAN…".into(),
        Some(EstablishPhase::TorDialing { attempt }) => {
            format!("Menghubungi via Tor (percobaan {attempt})…")
        }
        Some(EstablishPhase::TorWaitingPeer) => {
            "Menunggu peer terhubung via Tor…".into()
        }
        None => "Menghubungkan…".into(),
    }
}

pub(super) fn render_main(f: &mut Frame, app: &App) {
    let area = f.area();

    // UX-06: halaman 2 "ruang tunggu" mengambil alih SELURUH layar — tanpa
    // header, sidebar kontak, nama peer, isi pesan, modal, maupun notifikasi.
    // Sidebar+header yang tetap tampil akan tetap terlihat seperti aplikasi chat.
    if app.mode == Mode::InRoom && app.room_page == RoomPage::Waiting {
        render_waiting_page(f, app, area);
        return;
    }

    // Layout vertikal: header | separator | body | footer
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2), // header (1 motif + 1 status bar)
            Constraint::Length(1), // separator line
            Constraint::Min(3),    // body
            Constraint::Length(1), // footer
        ])
        .split(area);

    render_header(f, app, chunks[0]);
    render_separator(f, chunks[1]);

    let body = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(26), Constraint::Min(10)])
        .split(chunks[2]);

    render_contacts(f, app, body[0]);
    render_right_panel(f, app, body[1]);
    render_footer(f, area, footer_hint(app));

    if app.mode == Mode::AddContact {
        render_add_contact_modal(f, app, area);
    }
    if app.mode == Mode::RenameContact {
        render_rename_contact_modal(f, app, area);
    }
    if app.show_invite {
        render_invite_popup(f, app, area);
    }
    if app.pending_delete.is_some() {
        render_delete_confirm(f, app, area);
    }
    if app.mode == Mode::SendFile {
        render_send_file_modal(f, app, area);
    }
    if matches!(&app.file_transfer, FileTransferUiState::Received { .. }) {
        render_file_received_modal(f, app, area);
    }
    if matches!(&app.file_transfer, FileTransferUiState::ConfirmLarge(..)) {
        render_confirm_large_modal(f, app, area);
    }
    if app.blur_prompt_open {
        render_blur_scope_modal(f, app, area);
    }
}

/// UX-06: halaman 2 "ruang tunggu" — layar netral kalem berisi ornamen belah
/// ketupat kecil saja. Tidak ada nama peer, isi pesan, atau elemen yang
/// terlihat seperti aplikasi chat. Indikator `◆ n` kecil di pojok kanan bawah
/// menandai ada pesan masuk selagi di halaman ini.
fn render_waiting_page(f: &mut Frame, app: &App, area: Rect) {
    f.render_widget(Clear, area);

    let card = centered_rect_abs(16, 5, area);
    let lines = vec![
        Line::from(Span::styled("◇", Style::default().fg(DIM))),
        Line::from(""),
        Line::from(vec![
            Span::styled("◇ ", Style::default().fg(DIM)),
            Span::styled("◆", Style::default().fg(ACCENT)),
            Span::styled(" ◇", Style::default().fg(DIM)),
        ]),
        Line::from(""),
        Line::from(Span::styled("◇", Style::default().fg(DIM))),
    ];
    f.render_widget(Paragraph::new(lines).alignment(Alignment::Center), card);

    // Indikator pesan baru — kecil, tanpa label, pojok kanan bawah.
    if app.page_unread > 0 {
        let w = 12u16.min(area.width);
        let corner = Rect {
            x: area.x + area.width.saturating_sub(w),
            y: area.y + area.height.saturating_sub(2),
            width: w,
            height: 1,
        };
        f.render_widget(
            Paragraph::new(Span::styled(
                format!("◆ {} ", app.page_unread),
                Style::default().fg(ACCENT),
            ))
            .alignment(Alignment::Right),
            corner,
        );
    }

    // Hint sengaja seminimal mungkin.
    render_footer(f, area, Line::from(vec![d(" "), k("[Tab]")]));
}

pub(super) fn render_separator(f: &mut Frame, area: Rect) {
    let line = "─".repeat(area.width as usize);
    f.render_widget(
        Paragraph::new(Span::styled(line, Style::default().fg(DIM))),
        area,
    );
}

pub(super) fn render_header(f: &mut Frame, app: &App, area: Rect) {
    // Bagi header: motif belah ketupat (1 baris) | status bar (1 baris)
    let vrows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);

    // ── Motif (1 baris) — tanpa wordmark, hanya ornamen belah ketupat ────────
    let motif = Line::from(vec![
        Span::raw(" "),
        Span::styled(HEADER_MOTIF, Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
        Span::styled(" ◇", Style::default().fg(DIM)),
    ]);
    f.render_widget(Paragraph::new(motif), vrows[0]);

    // ── Status bar: [pill transport]   <status sesi>            fingerprint ──────
    let fp_short = app
        .keys
        .as_ref()
        .map(|k| format_fingerprint_short(&k.fingerprint))
        .unwrap_or_default();

    // Transport sebagai PILL (reverse-video) — tampak modern, bukan teks polos.
    let pill = |label: String, bg: Color| {
        Span::styled(
            label,
            Style::default()
                .fg(Color::Black)
                .bg(bg)
                .add_modifier(Modifier::BOLD),
        )
    };
    let transport_pill: Span = if app.tor_restarting {
        let spinner = SPINNER[(app.tick_count % SPINNER_LEN) as usize];
        pill(format!(" {spinner} UPDATING "), WARNING)
    } else if app.tor_active() {
        // CX (v0.7): ONLINE hanya bila descriptor diyakini ter-publish
        // (status_events arti). Sebelumnya badge menyala begitu launch_service
        // return — padahal publikasi descriptor berlanjut 1-2 menit dan peer
        // belum bisa menemukan kita → user dial prematur lalu mengira macet.
        if app.tor_reachable() {
            pill(" ◉ ONLINE ".to_string(), ACCENT)
        } else {
            let spinner = SPINNER[(app.tick_count % SPINNER_LEN) as usize];
            pill(format!(" {spinner} PUBLISHING "), WARNING)
        }
    } else if app.tor_connecting {
        let spinner = SPINNER[(app.tick_count % SPINNER_LEN) as usize];
        // Elapsed time di pill: bootstrap+launch Tor normalnya 30-60 dtk —
        // tanpa angka ini, tunggu lama terlihat identik dengan macet.
        match app.tor_connecting_elapsed_secs() {
            Some(s) => pill(format!(" {spinner} LINKING {s}s "), WARNING),
            None => pill(format!(" {spinner} LINKING "), WARNING),
        }
    } else {
        pill(" ⌂ LOCAL ".to_string(), Color::Gray)
    };

    // Status sesi / notifikasi — pakai dot berwarna semantik.
    let status_span: Span = if let Some(notif) = &app.notification {
        let color = match notif.level {
            NotifLevel::Error => ERROR,
            NotifLevel::Warn => WARNING,
            NotifLevel::Success => SUCCESS,
            NotifLevel::Info => DIM,
        };
        Span::styled(notif.text.clone(), Style::default().fg(color))
    } else {
        match app.room {
            RoomState::None => Span::styled("○ idle", Style::default().fg(DIM)),
            RoomState::Connecting => {
                // CX (v0.7): fase granular + elapsed, bukan spinner buta —
                // pola sama dengan `LINKING Ns` (v0.5.7).
                let spinner = SPINNER[(app.tick_count % SPINNER_LEN) as usize];
                let peer = app.peer_name.as_deref().unwrap_or("peer");
                let phase = connect_phase_short(app.connect_phase);
                let label = match app.connect_elapsed_secs() {
                    Some(s) => format!("{spinner} {peer} · {phase} · {s}s"),
                    None => format!("{spinner} {peer} · {phase}"),
                };
                Span::styled(label, Style::default().fg(WARNING))
            }
            RoomState::Handshaking => {
                let spinner = SPINNER[(app.tick_count % SPINNER_LEN) as usize];
                let peer = app.peer_name.as_deref().unwrap_or("peer");
                let hs_secs = app.handshake_elapsed_secs().unwrap_or(0);
                // M10: dial Tor sukses = app peer jalan; handshake yang sunyi
                // > 10 dtk berarti dia kemungkinan belum membuka room — katakan
                // itu, jangan biarkan "handshake…" terlihat macet.
                let label = if app.hs_tor_initiator && hs_secs > 10 {
                    format!("{spinner} {peer} online · menunggu dia buka room · {hs_secs}s")
                } else {
                    format!("{spinner} {peer} · handshake…")
                };
                Span::styled(label, Style::default().fg(WARNING))
            }
            RoomState::Open => Span::styled(
                format!("● {}", app.peer_name.as_deref().unwrap_or("peer")),
                Style::default().fg(SUCCESS).add_modifier(Modifier::BOLD),
            ),
            RoomState::PeerLeft | RoomState::Closed => {
                Span::styled("✕ sesi ditutup", Style::default().fg(ERROR))
            }
        }
    };

    // Kiri (pill + status) | kanan (fingerprint, rata kanan).
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(10), Constraint::Length(16)])
        .split(vrows[1]);

    // SEC-06: obfs4 badge — tampil hanya jika obfs4proxy ditemukan di PATH.
    let obfs4_label = app.obfs4_status.badge_label();
    let obfs4_span = if !obfs4_label.is_empty() {
        Span::styled(
            obfs4_label,
            Style::default().fg(Color::Black).bg(DIM).add_modifier(Modifier::BOLD),
        )
    } else {
        Span::raw("")
    };

    // MEM-2: badge peringatan bila mlock gagal (secret bisa ter-swap ke disk).
    let mlock_span = if app.mlock_failed {
        Span::styled(
            " ⚠ swap ",
            Style::default().fg(Color::Black).bg(WARNING).add_modifier(Modifier::BOLD),
        )
    } else {
        Span::raw("")
    };

    let left = Line::from(vec![
        Span::raw(" "),
        transport_pill,
        obfs4_span,
        mlock_span,
        Span::raw("   "),
        status_span,
    ]);
    f.render_widget(Paragraph::new(left), cols[0]);

    let right = Line::from(Span::styled(
        format!("{fp_short} "),
        Style::default().fg(DIM),
    ));
    f.render_widget(Paragraph::new(right).alignment(Alignment::Right), cols[1]);
}

pub(super) fn render_contacts(f: &mut Frame, app: &App, area: Rect) {
    // Title row
    let title_area = Rect { height: 1, ..area };
    let list_area = Rect {
        y: area.y + 1,
        height: area.height.saturating_sub(1),
        ..area
    };

    f.render_widget(
        Paragraph::new(Span::styled(
            "CONTACTS",
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        )),
        title_area,
    );

    let items: Vec<ListItem> = if app.contacts.is_empty() {
        vec![
            ListItem::new(Line::from("")),
            ListItem::new(Line::from(Span::styled(
                "  Belum ada kontak.",
                Style::default().fg(DIM).add_modifier(Modifier::ITALIC),
            ))),
            ListItem::new(Line::from("")),
            ListItem::new(Line::from(vec![
                Span::styled("  ", Style::default()),
                Span::styled("[a]", Style::default().fg(ACCENT)),
                Span::styled(" untuk menambah.", Style::default().fg(DIM)),
            ])),
        ]
    } else {
        app.contacts
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let selected = i == app.selected;
                // PS (v0.7): tiga status pasif — ● sesi aktif dengan kita
                // sekarang, label waktu "terakhir sesi run ini", atau polos
                // (tidak diketahui — TANPA klaim "offline", PS-AC-01).
                let is_active = app.room == RoomState::Open
                    && app.current_peer_pub == Some(c.ed25519_pub);
                let presence = if is_active {
                    None
                } else {
                    app.presence_label(&c.ed25519_pub)
                };
                // Nick dipendekkan bila ada label waktu agar muat di sidebar.
                let nick_max = if presence.is_some() { 12 } else { 18 };
                let nick = truncate_nick(&c.nickname, nick_max);
                let marker = if is_active {
                    "●"
                } else if c.onion.is_some() {
                    "◎"
                } else {
                    "○"
                };
                let presence_span = match &presence {
                    Some(label) => Span::styled(
                        format!(" · {label}"),
                        Style::default().fg(DIM),
                    ),
                    None => Span::raw(""),
                };

                if selected {
                    let m_style = if is_active {
                        Style::default().fg(SUCCESS)
                    } else {
                        Style::default().fg(ACCENT)
                    };
                    ListItem::new(Line::from(vec![
                        Span::styled("▸ ", Style::default().fg(ACCENT)),
                        Span::styled(marker, m_style),
                        Span::styled(
                            format!("  {nick}"),
                            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                        ),
                        presence_span,
                    ]))
                } else {
                    let m_style = if is_active {
                        Style::default().fg(SUCCESS)
                    } else if c.onion.is_some() {
                        Style::default().fg(ACCENT)
                    } else {
                        Style::default().fg(DIM)
                    };
                    ListItem::new(Line::from(vec![
                        Span::raw("  "),
                        Span::styled(marker, m_style),
                        Span::styled(format!("  {nick}"), Style::default().fg(TEXT)),
                        presence_span,
                    ]))
                }
            })
            .collect()
    };

    // Sidebar: hanya border kanan sebagai pemisah
    let list = List::new(items).block(
        Block::default()
            .borders(Borders::RIGHT)
            .border_style(Style::default().fg(DIM)),
    );
    f.render_widget(list, list_area);
}

pub(super) fn render_right_panel(f: &mut Frame, app: &App, area: Rect) {
    match app.mode {
        Mode::Browsing | Mode::AddContact | Mode::RenameContact => render_idle_panel(f, app, area),
        // FT-01: SendFile tetap render panel chat (modal prompt di-overlay Fase 2).
        Mode::InRoom | Mode::SendFile => render_chat_panel(f, app, area),
    }
}

pub(super) fn render_idle_panel(f: &mut Frame, app: &App, area: Rect) {
    if app.contacts.is_empty() {
        // Empty state guidance
        let lines = vec![
            Line::from(""),
            Line::from(Span::styled(
                "  Mulai dengan:",
                Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from(vec![
                Span::styled("  1.  ", Style::default().fg(ACCENT)),
                Span::styled("Tekan [i] untuk melihat identitasmu.", Style::default().fg(DIM)),
            ]),
            Line::from(vec![
                Span::styled("  2.  ", Style::default().fg(ACCENT)),
                Span::styled("Bagikan invite code ke peer via channel aman lain.", Style::default().fg(DIM)),
            ]),
            Line::from(vec![
                Span::styled("  3.  ", Style::default().fg(ACCENT)),
                Span::styled("Minta peer membagikan invite-nya.", Style::default().fg(DIM)),
            ]),
            Line::from(vec![
                Span::styled("  4.  ", Style::default().fg(ACCENT)),
                Span::styled("Tekan [a] dan paste invite code peer.", Style::default().fg(DIM)),
            ]),
        ];
        f.render_widget(Paragraph::new(lines), area);
    } else if !app.contacts.is_empty() {
        // Contact detail panel untuk kontak yang dipilih
        let c = &app.contacts[app.selected];
        // NET-1: tampilkan transport nyata sesuai status LAN opt-in.
        let transport_line = match (c.onion.is_some(), app.lan_enabled) {
            (true, true) => Line::from(vec![
                Span::styled("  ◎", Style::default().fg(ACCENT)),
                Span::styled("  LAN + ", Style::default().fg(DIM)),
                Span::styled("Tor", Style::default().fg(ACCENT)),
            ]),
            (true, false) => Line::from(vec![
                Span::styled("  ◎  ", Style::default().fg(ACCENT)),
                Span::styled("Tor", Style::default().fg(ACCENT)),
            ]),
            (false, true) => Line::from(Span::styled("  ○  LAN", Style::default().fg(DIM))),
            (false, false) => Line::from(Span::styled(
                "  ⚠  LAN-only (LAN nonaktif — --lan)",
                Style::default().fg(WARNING),
            )),
        };
        let fp = format_fingerprint(&hex::encode(c.ed25519_pub));
        let lines = vec![
            Line::from(""),
            Line::from(Span::styled(
                format!("  {}", c.nickname),
                Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            transport_line,
            Line::from(""),
            Line::from(Span::styled("  Fingerprint:", Style::default().fg(DIM))),
            Line::from(Span::styled(
                format!("  {fp}"),
                Style::default().fg(DIM),
            )),
            Line::from(""),
            Line::from(Span::styled(
                "  [Enter] buka sesi   [r] ubah nama   [d] hapus",
                Style::default().fg(DIM),
            )),
        ];
        f.render_widget(Paragraph::new(lines), area);
    }
}

pub(super) fn render_chat_panel(f: &mut Frame, app: &App, area: Rect) {
    // Split: title | messages | ft-status | separator | input
    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // title row (selaras dengan "CONTACTS")
            Constraint::Min(1),    // chat messages
            Constraint::Length(1), // FT-01: status transfer aktif
            Constraint::Length(1), // separator
            Constraint::Length(1), // input line
        ])
        .split(area);

    // Title row — mirip "CONTACTS" di sidebar
    let peer = app.peer_name.as_deref().unwrap_or("peer");
    let peer_has_tor = app.contacts.iter()
        .find(|c| c.nickname == peer)
        .map(|c| c.onion.is_some())
        .unwrap_or(false);
    let (marker, marker_style) = if peer_has_tor {
        ("◎", Style::default().fg(ACCENT))
    } else {
        ("○", Style::default().fg(DIM))
    };
    let mut title_spans: Vec<Span> = match app.room {
        RoomState::Open => vec![
            Span::styled("SESI", Style::default().fg(DIM)),
            Span::styled("  ·  ", Style::default().fg(DIM)),
            Span::styled(marker, marker_style),
            Span::styled(
                format!("  {peer}"),
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            ),
            Span::styled("  ●", Style::default().fg(SUCCESS)),
        ],
        RoomState::Connecting | RoomState::Handshaking => vec![
            Span::styled("SESI", Style::default().fg(DIM)),
            Span::styled("  ·  ", Style::default().fg(DIM)),
            Span::styled(marker, marker_style),
            Span::styled(format!("  {peer}"), Style::default().fg(WARNING)),
        ],
        RoomState::PeerLeft | RoomState::Closed => vec![
            Span::styled("SESI", Style::default().fg(DIM)),
            Span::styled("  ·  ", Style::default().fg(DIM)),
            Span::styled(marker, marker_style),
            Span::styled(format!("  {peer}"), Style::default().fg(ERROR)),
            Span::styled("  ✕", Style::default().fg(ERROR)),
        ],
        RoomState::None => vec![
            Span::styled("SESI", Style::default().fg(DIM)),
        ],
    };
    // UX-05: badge status mode buram di baris judul sesi.
    if app.blur_enabled {
        let label = if app.blur_synced { "  ≈ buram (berdua)" } else { "  ≈ buram" };
        title_spans.push(Span::styled(label, Style::default().fg(DIM)));
    }
    f.render_widget(Paragraph::new(Line::from(title_spans)), rows[0]);

    // Chat messages — scroll wrap-aware. Seluruh riwayat dirender sebagai satu
    // Paragraph, lalu digeser dengan `.scroll()` yang di ratatui diterapkan
    // SETELAH word-wrap: pesan panjang yang ter-wrap tidak lagi mendorong
    // pesan terbaru keluar dari layar (bug lama: hitungan mengira 1 pesan =
    // 1 baris). `chat_scroll == 0` = selalu ter-pin ke pesan paling baru.
    let inner = rows[1];
    // Catat dimensi viewport supaya key handler bisa hitung baris visual.
    app.chat_viewport.set((inner.width, inner.height));

    // UX-04: match pencarian yang sedang disorot ikut memakai marker seleksi;
    // semua kemunculan query disorot di dalam teks pesan.
    let current_match = if app.search_active {
        app.search_matches.get(app.search_cursor).copied()
    } else {
        None
    };
    let query = if app.search_active && !app.search_query.is_empty() {
        Some(app.search_query.as_str())
    } else {
        None
    };

    let mut lines: Vec<Line> = Vec::new();
    for (i, msg) in app.messages.iter().enumerate() {
        let selected = app.select_reply_idx == Some(i) || current_match == Some(i);
        // UX-05: mode buram — semua pesan kecuali BLUR_KEEP_RECENT terbaru
        // diredupkan (style-only, tidak mempengaruhi hitungan wrap).
        let dim = app.blur_enabled && i + BLUR_KEEP_RECENT < app.messages.len();
        lines.extend(render_chat_line(msg, selected, query, dim));
    }

    // Connecting/Handshaking spinner — ikut masuk paragraph sehingga baris
    // tambahannya otomatis terhitung oleh line_count di bawah.
    if matches!(app.room, RoomState::Connecting | RoomState::Handshaking) {
        let spinner = SPINNER[(app.tick_count % SPINNER_LEN) as usize];
        // CX (v0.7): tahapan nyata + elapsed, bukan "Menghubungkan…" buta.
        // M10: handshake sunyi > 10 dtk pasca dial-Tor-sukses = app peer jalan
        // tapi dia belum buka room — sampaikan itu apa adanya.
        let hs_waiting = app.room == RoomState::Handshaking
            && app.hs_tor_initiator
            && app.handshake_elapsed_secs().unwrap_or(0) > 10;
        let headline = if hs_waiting {
            format!("  {spinner}  Perangkat {peer} online — menunggu dia membuka room…")
        } else if app.room == RoomState::Handshaking {
            format!("  {spinner}  Handshake terenkripsi dengan {peer}…")
        } else {
            let phase = connect_phase_long(app.connect_phase);
            match app.connect_elapsed_secs() {
                Some(s) => format!("  {spinner}  {phase} ({s} dtk)"),
                None => format!("  {spinner}  {phase}"),
            }
        };
        lines.push(Line::from(Span::styled(
            headline,
            Style::default().fg(WARNING),
        )));
        lines.push(Line::from(""));
        if hs_waiting {
            lines.push(Line::from(Span::styled(
                "  Aplikasinya jalan, room belum dibuka. Koneksi tersambung otomatis",
                Style::default().fg(DIM),
            )));
            lines.push(Line::from(Span::styled(
                "  begitu dia menekan Enter di kontakmu (jendela ±2 menit).",
                Style::default().fg(DIM),
            )));
        } else {
            lines.push(Line::from(Span::styled(
                "  Menunggu peer masuk sesi. Peer harus juga menekan Enter.",
                Style::default().fg(DIM),
            )));
        }
        // Koneksi pertama via Tor memang bisa lama (publikasi descriptor onion
        // 1-2 menit) — katakan apa adanya supaya tunggu wajar tidak terlihat
        // seperti aplikasi macet. Muncul hanya bila fase Tor & sudah > 20 dtk.
        if matches!(
            app.connect_phase,
            Some(EstablishPhase::TorDialing { .. }) | Some(EstablishPhase::TorWaitingPeer)
        ) && app.connect_elapsed_secs().unwrap_or(0) > 20
        {
            lines.push(Line::from(Span::styled(
                "  Koneksi pertama via Tor bisa butuh 1-2 menit (publikasi alamat onion).",
                Style::default().fg(DIM),
            )));
        }
    }

    let para = Paragraph::new(lines).wrap(Wrap { trim: false });
    // line_count memakai algoritma wrap yang sama dengan render — eksak.
    let total_visual = para.line_count(inner.width);
    let inner_h = inner.height as usize;
    let max_scroll = total_visual.saturating_sub(inner_h);
    let effective_scroll = app.chat_scroll.min(max_scroll);
    let scroll_y = total_visual
        .saturating_sub(inner_h + effective_scroll)
        .min(u16::MAX as usize) as u16;
    f.render_widget(para.scroll((scroll_y, 0)), inner);

    // Indikator overlay 1 baris — dirender DI ATAS paragraph (bukan sebagai
    // baris di dalamnya) supaya tidak mengganggu perhitungan scroll.
    if effective_scroll > 0 {
        let top = Rect { height: 1, ..inner };
        f.render_widget(Clear, top);
        f.render_widget(
            Paragraph::new(Span::styled(
                "  ↑ riwayat  [PageUp/PageDown]  [End] ke bawah",
                Style::default().fg(DIM).add_modifier(Modifier::ITALIC),
            )),
            top,
        );
        if app.unread_below > 0 {
            let bottom = Rect {
                y: inner.y + inner.height.saturating_sub(1),
                height: 1,
                ..inner
            };
            f.render_widget(Clear, bottom);
            f.render_widget(
                Paragraph::new(Span::styled(
                    format!("  ↓ {} pesan baru — [End] ke bawah", app.unread_below),
                    Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                )),
                bottom,
            );
        }
    }

    // rows[2]: FT status, mode cari, mode pilih-pesan, atau reply context
    let ft_line = if app.search_active {
        let total = app.search_matches.len();
        let pos = if total == 0 { 0 } else { app.search_cursor + 1 };
        let count_style = if total == 0 {
            Style::default().fg(DIM)
        } else {
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
        };
        Line::from(vec![
            Span::styled("  ⌕ ", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
            Span::styled("cari: ", Style::default().fg(DIM)),
            Span::styled(format!("{}▏", app.search_query), Style::default().fg(TEXT)),
            Span::styled(format!("  {pos}/{total}  "), count_style),
            Span::styled("[↑↓] lompat  [Enter/Esc] tutup", Style::default().fg(DIM)),
        ])
    } else if app.select_reply_idx.is_some() {
        Line::from(vec![
            Span::styled("  ▸ ", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
            Span::styled("Pilih pesan untuk dibalas  ", Style::default().fg(DIM)),
            Span::styled("[↑↓] pindah  [Enter] balas  [Esc] batal", Style::default().fg(ACCENT)),
        ])
    } else {
    match &app.file_transfer {
        FileTransferUiState::None | FileTransferUiState::Prompting(..) => {
            if let Some(ref quote) = app.replying_to {
                Line::from(vec![
                    Span::styled("  ↩ ", Style::default().fg(ACCENT)),
                    Span::styled("Membalas: ", Style::default().fg(DIM)),
                    Span::styled(
                        format!("\"{quote}\""),
                        Style::default().fg(DIM).add_modifier(Modifier::ITALIC),
                    ),
                    Span::styled("  [Esc batal]", Style::default().fg(DIM)),
                ])
            } else {
                Line::from("")
            }
        }
        FileTransferUiState::Received { name, is_image, .. } => {
            let hint = if *is_image { "[S] [L] [T]" } else { "[S] [T]" };
            Line::from(vec![
                Span::styled("  ✓ ", Style::default().fg(SUCCESS).add_modifier(Modifier::BOLD)),
                Span::styled(format!("'{name}' diterima  "), Style::default().fg(DIM)),
                Span::styled(hint, Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
            ])
        }
        FileTransferUiState::Sending { name, total, sent } => {
            let pct = if *total > 0 { sent * 100 / total } else { 0 };
            let spinner = SPINNER[(app.tick_count % SPINNER_LEN) as usize];
            Line::from(vec![
                Span::styled(format!("  {spinner} "), Style::default().fg(WARNING)),
                Span::styled(format!("Mengirim {name}  "), Style::default().fg(DIM)),
                Span::styled(format!("{pct}%"), Style::default().fg(WARNING).add_modifier(Modifier::BOLD)),
            ])
        }
        FileTransferUiState::Receiving { name, total, received } => {
            let pct = if *total > 0 { received * 100 / total } else { 0 };
            let spinner = SPINNER[(app.tick_count % SPINNER_LEN) as usize];
            Line::from(vec![
                Span::styled(format!("  {spinner} "), Style::default().fg(ACCENT)),
                Span::styled(format!("Menerima {name}  "), Style::default().fg(DIM)),
                Span::styled(format!("{pct}%"), Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
            ])
        }
        FileTransferUiState::ConfirmLarge(header, _) => {
            let mb = header.total_bytes / 1_048_576;
            Line::from(vec![
                Span::styled("  ⚠ ", Style::default().fg(WARNING).add_modifier(Modifier::BOLD)),
                Span::styled(format!("'{}' ({mb} MB) — kirim?  ", header.name), Style::default().fg(DIM)),
                Span::styled("[Y] [N]", Style::default().fg(WARNING).add_modifier(Modifier::BOLD)),
            ])
        }
    }
    };
    f.render_widget(Paragraph::new(ft_line), rows[2]);

    // Input separator (rows[3])
    render_separator(f, rows[3]);

    // Input line (rows[4]) — visible saat room Open, disembunyikan saat SendFile modal aktif
    let input_line = if app.room == RoomState::Open && app.mode != Mode::SendFile {
        let prompt = if app.replying_to.is_some() { "↩ " } else { "› " };
        Line::from(vec![
            Span::styled(prompt, Style::default().fg(ACCENT)),
            Span::styled(app.input.clone(), Style::default().fg(TEXT)),
            Span::styled("▏", Style::default().fg(ACCENT)),
        ])
    } else if app.mode == Mode::SendFile {
        Line::from("") // input tertutup modal kirim file
    } else {
        Line::from(Span::styled(
            "  [Esc] keluar sesi",
            Style::default().fg(DIM),
        ))
    };
    f.render_widget(Paragraph::new(input_line), rows[4]);
}

/// Varian netral `render_chat_line` untuk keperluan PENGHITUNGAN baris visual
/// (bukan render) — dipanggil `msg_visual_rows` di chat.rs. Argumen dekoratif
/// (seleksi, highlight) tidak mengubah lebar kolom, jadi hasil hitung wrap identik.
pub(in crate::tui) fn render_chat_line_plain(
    line: &super::super::types::ChatLine,
) -> Vec<Line<'static>> {
    render_chat_line(line, false, None, false)
}

/// Pecah `text` menjadi span-span dengan semua kemunculan `query` disorot
/// (case-insensitive ASCII — byte-length preserving, aman untuk slicing).
/// Tanpa query → satu span polos dengan `base`.
fn spans_with_highlight(text: &str, base: Style, query: Option<&str>) -> Vec<Span<'static>> {
    let Some(q) = query.filter(|q| !q.is_empty()) else {
        return vec![Span::styled(text.to_string(), base)];
    };
    let hl = Style::default().fg(Color::Black).bg(WARNING);
    let lower = text.to_ascii_lowercase();
    let q_lower = q.to_ascii_lowercase();
    let mut spans = Vec::new();
    let mut pos = 0usize;
    while let Some(found) = lower[pos..].find(&q_lower) {
        let start = pos + found;
        let end = start + q_lower.len();
        if start > pos {
            spans.push(Span::styled(text[pos..start].to_string(), base));
        }
        spans.push(Span::styled(text[start..end].to_string(), hl));
        pos = end;
    }
    if pos < text.len() {
        spans.push(Span::styled(text[pos..].to_string(), base));
    }
    if spans.is_empty() {
        spans.push(Span::styled(String::new(), base));
    }
    spans
}

pub(super) fn render_chat_line(
    line: &super::super::types::ChatLine,
    selected: bool,
    query: Option<&str>,
    dim: bool,
) -> Vec<Line<'static>> {
    // UX-05: mode buram — semua style dasar diredupkan (fg DIM + modifier DIM).
    // Highlight pencarian TIDAK ikut diredupkan (diterapkan di atas base style)
    // supaya match tetap bisa ditemukan di area buram. Style-only: lebar kolom
    // tak berubah, hitungan wrap tetap identik dengan render_chat_line_plain.
    let dim_style = Style::default().fg(DIM).add_modifier(Modifier::DIM);
    let sd = |s: Style| if dim { dim_style } else { s };

    // Reply UX-02: baris pertama diberi marker "▸" saat pesan ini sedang
    // disorot dalam mode pilih-pesan (Ctrl+R), pengganti indent 2-spasi biasa.
    let marker = if selected {
        Span::styled("▸ ", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD))
    } else {
        Span::raw("  ")
    };

    // Cek apakah pesan adalah reply (format: `↩ "quote"\nactual`)
    if let Some((quote, actual)) = parse_reply_text(&line.text) {
        let (arrow, arrow_style, text_style) = match line.who {
            Who::Me   => ("  → ", Style::default().fg(SUCCESS).add_modifier(Modifier::BOLD), Style::default().fg(SUCCESS)),
            Who::Peer => ("  ← ", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),  Style::default()),
            Who::System => ("  ·  ", Style::default().fg(DIM), Style::default().fg(DIM)),
        };
        // Baris 1: marker seleksi + kutipan (dim, italic)
        let mut quote_spans = vec![marker, Span::styled("   ╷ ", sd(Style::default().fg(DIM)))];
        quote_spans.extend(spans_with_highlight(
            quote,
            sd(Style::default().fg(DIM).add_modifier(Modifier::ITALIC)),
            query,
        ));
        // Baris 2: actual reply
        let mut actual_spans = vec![Span::styled(arrow, sd(arrow_style))];
        actual_spans.extend(spans_with_highlight(actual, sd(text_style), query));
        return vec![Line::from(quote_spans), Line::from(actual_spans)];
    }

    // Pesan biasa — satu baris
    vec![match line.who {
        Who::Me => {
            let mut spans = vec![
                marker,
                Span::styled("→ ", sd(Style::default().fg(SUCCESS).add_modifier(Modifier::BOLD))),
            ];
            spans.extend(spans_with_highlight(&line.text, sd(Style::default().fg(SUCCESS)), query));
            Line::from(spans)
        }
        Who::Peer => {
            let mut spans = vec![
                marker,
                Span::styled("← ", sd(Style::default().fg(ACCENT).add_modifier(Modifier::BOLD))),
            ];
            spans.extend(spans_with_highlight(&line.text, sd(Style::default()), query));
            Line::from(spans)
        }
        Who::System => {
            let mut spans = vec![
                marker,
                Span::styled(" ·  ", sd(Style::default().fg(DIM).add_modifier(Modifier::ITALIC))),
            ];
            spans.extend(spans_with_highlight(
                &line.text,
                sd(Style::default().fg(DIM).add_modifier(Modifier::ITALIC)),
                query,
            ));
            Line::from(spans)
        }
    }]
}
