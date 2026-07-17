//! Rendering: modals — add contact, rename contact, delete confirm, invite popup, file received.

use ratatui::layout::{Alignment, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph, Wrap};
use ratatui::Frame;

use super::theme::{ACCENT, DIM, ERROR, TEXT, WARNING};
use super::helpers::{centered_rect_abs, centered_rect_pct, format_fingerprint};
use super::super::app::App;
use super::super::types::{FileTransferUiState, RoomState};

/// UX-05: modal pilihan cakupan mode buram (dibuka Ctrl+B saat non-aktif).
pub(super) fn render_blur_scope_modal(f: &mut Frame, app: &App, area: Rect) {
    let popup = centered_rect_abs(56, 8, area);
    f.render_widget(Clear, popup);

    let lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            "  MODE BURAM",
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(
            format!("  Buramkan semua pesan kecuali {} terbaru.", super::super::chat::BLUR_KEEP_RECENT),
            Style::default().fg(DIM),
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled("  [L]", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
            Span::styled(" hanya saya   ", Style::default().fg(DIM)),
            Span::styled("[B]", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
            Span::styled(
                if app.peer_blur_capable && app.room == RoomState::Open {
                    " kami berdua   "
                } else {
                    " kami berdua (peer tak mendukung)   "
                },
                Style::default().fg(DIM),
            ),
            Span::styled("[Esc]", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
            Span::styled(" batal", Style::default().fg(DIM)),
        ]),
    ];

    f.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(ACCENT)),
        ),
        popup,
    );
}

pub(super) fn render_add_contact_modal(f: &mut Frame, app: &App, area: Rect) {
    // Tinggi 15: cukup untuk 2 baris input sehingga seluruh invite code terlihat.
    let popup = centered_rect_abs(68, 15, area);
    f.render_widget(Clear, popup);

    // Konten dalam modal: 68 - 2 border = 66 char wide.
    // Prefix "  ▸  " = 5 char → tiap baris teks = 61 char.
    // Invite code ~88 char → cukup 2 baris (61 + 27 = 88).
    let line_w: usize = 61;
    let sep = "─".repeat(62);
    let buf = &app.add_buffer;
    let chars: Vec<char> = buf.chars().collect();

    // Bangun 2 baris input (selalu 2 slot agar tinggi modal tetap).
    let (input_line1, input_line2) = if chars.is_empty() {
        // Placeholder: baris 1 DIM, baris 2 kosong.
        (
            Line::from(vec![
                Span::styled("  ▸  ", Style::default().fg(DIM)),
                Span::styled("Paste invite code di sini…", Style::default().fg(DIM)),
            ]),
            Line::from(""),
        )
    } else if chars.len() <= line_w {
        // Muat 1 baris — cursor di baris 1, baris 2 kosong.
        (
            Line::from(vec![
                Span::styled("  ▸  ", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
                Span::styled(chars.iter().collect::<String>(), Style::default().fg(TEXT)),
                Span::styled("▏", Style::default().fg(ACCENT)),
            ]),
            Line::from(""),
        )
    } else {
        // Melebihi 1 baris → wrap ke baris 2 (cursor di akhir baris 2).
        let first: String = chars[..line_w].iter().collect();
        let rest_chars = &chars[line_w..];
        // Baris 2 maks line_w char juga (kode lebih dari 122 char sangat jarang).
        let second: String = if rest_chars.len() > line_w {
            let t: String = rest_chars[..line_w - 1].iter().collect();
            format!("{t}…")
        } else {
            rest_chars.iter().collect()
        };
        (
            Line::from(vec![
                Span::styled("  ▸  ", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
                Span::styled(first, Style::default().fg(TEXT)),
            ]),
            Line::from(vec![
                Span::styled("     ", Style::default()),
                Span::styled(second, Style::default().fg(TEXT)),
                Span::styled("▏", Style::default().fg(ACCENT)),
            ]),
        )
    };

    let lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            "  ⊕  Tempel invite code teman di bawah ini.",
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(format!("  {sep}"), Style::default().fg(DIM))),
        Line::from(""),
        input_line1,
        input_line2,
        Line::from(""),
        Line::from(Span::styled(
            "     ↳ tambah spasi + nickname untuk memberi nama (opsional)",
            Style::default().fg(DIM),
        )),
        Line::from(Span::styled(format!("  {sep}"), Style::default().fg(DIM))),
        Line::from(""),
        Line::from(vec![
            Span::styled("  ", Style::default()),
            Span::styled("[Enter]", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
            Span::styled(" simpan   ", Style::default().fg(DIM)),
            Span::styled("[Esc]", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
            Span::styled(" batal", Style::default().fg(DIM)),
        ]),
    ];

    f.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Left)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(ACCENT))
                    .title(Span::styled(
                        " ◆ Tambah Kontak ",
                        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                    )),
            ),
        popup,
    );
}

pub(super) fn render_rename_contact_modal(f: &mut Frame, app: &App, area: Rect) {
    let popup = centered_rect_abs(54, 13, area);
    f.render_widget(Clear, popup);

    let current = app.contacts.get(app.selected).map(|c| c.nickname.as_str()).unwrap_or("");
    let sep = "─".repeat(46);
    let buf = &app.rename_buffer;
    let has_input = !buf.is_empty();

    let input_line = if has_input {
        Line::from(vec![
            Span::styled("  ▸  ", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
            Span::styled(buf.clone(), Style::default().fg(TEXT)),
            Span::styled("▏", Style::default().fg(ACCENT)),
        ])
    } else {
        Line::from(vec![
            Span::styled("  ▸  ", Style::default().fg(DIM)),
            Span::styled("Nama baru…", Style::default().fg(DIM)),
        ])
    };

    let lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            "  ✎  Masukkan nama baru untuk kontak ini.",
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        )),
        Line::from(vec![
            Span::styled("     Saat ini: ", Style::default().fg(DIM)),
            Span::styled(current.to_string(), Style::default().fg(TEXT)),
        ]),
        Line::from(""),
        Line::from(Span::styled(format!("  {sep}"), Style::default().fg(DIM))),
        Line::from(""),
        input_line,
        Line::from(""),
        Line::from(Span::styled(format!("  {sep}"), Style::default().fg(DIM))),
        Line::from(""),
        Line::from(vec![
            Span::styled("  ", Style::default()),
            Span::styled("[Enter]", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
            Span::styled(" simpan   ", Style::default().fg(DIM)),
            Span::styled("[Esc]", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
            Span::styled(" batal", Style::default().fg(DIM)),
        ]),
    ];

    f.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Left)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(ACCENT))
                    .title(Span::styled(
                        " ✎ Ganti Nama ",
                        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
                    )),
            ),
        popup,
    );
}

pub(super) fn render_delete_confirm(f: &mut Frame, app: &App, area: Rect) {
    let Some(idx) = app.pending_delete else { return };
    let nick = app.contacts.get(idx).map(|c| c.nickname.as_str()).unwrap_or("kontak ini");
    let popup = centered_rect_abs(50, 6, area);
    f.render_widget(Clear, popup);

    let lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            format!("  Hapus '{nick}'?"),
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(
            "  [y] konfirmasi   tombol lain batal",
            Style::default().fg(DIM),
        )),
        Line::from(""),
    ];

    f.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(ERROR)),
        ),
        popup,
    );
}

/// FT-01: modal prompt path file saat Mode::SendFile aktif.
pub(super) fn render_send_file_modal(f: &mut Frame, app: &App, area: Rect) {
    let popup = centered_rect_abs(64, 10, area);
    f.render_widget(Clear, popup);

    let (border_color, hint) = if !app.peer_ft_capable {
        (ERROR, "  Peer belum mendukung file transfer.")
    } else if app.room != RoomState::Open {
        (ERROR, "  Sesi tidak aktif.")
    } else {
        (ACCENT, "  Masukkan path file yang akan dikirim:")
    };

    let lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            "KIRIM FILE",
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(hint, Style::default().fg(DIM))),
        Line::from(""),
        Line::from(vec![
            Span::styled("  ", Style::default()),
            Span::styled(app.send_file_buffer.clone(), Style::default().fg(TEXT)),
            Span::styled("▏", Style::default().fg(ACCENT)),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            "  [Enter] kirim   [Esc] batal",
            Style::default().fg(DIM),
        )),
    ];

    f.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Left)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(border_color)),
            ),
        popup,
    );
}

/// FT-01: modal prompt setelah file diterima dan SHA-256 terverifikasi.
/// Menunggu pilihan user: [S] Simpan  [L] Lihat inline (image saja)  [T] Tolak.
pub(super) fn render_file_received_modal(f: &mut Frame, app: &App, area: Rect) {
    let FileTransferUiState::Received { name, data, is_image } = &app.file_transfer else { return };

    let size_str = {
        let bytes = data.len();
        if bytes >= 1_048_576 {
            format!("{:.1} MB", bytes as f64 / 1_048_576.0)
        } else {
            format!("{} KB", bytes / 1024)
        }
    };

    let peer = app.peer_name.as_deref().unwrap_or("Peer");
    let mime = infer::get(data)
        .map(|k| k.mime_type().to_string())
        .unwrap_or_else(|| "application/octet-stream".to_string());

    let keys_hint = if *is_image {
        "  [S] Simpan   [L] Lihat inline   [T] Tolak"
    } else {
        "  [S] Simpan ke disk   [T] Tolak"
    };

    let height: u16 = 10;
    let popup = centered_rect_abs(64, height, area);
    f.render_widget(Clear, popup);

    let lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            "TRANSFER FILE MASUK",
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(
            format!("  ◎ {peer} mengirim: {name}"),
            Style::default().fg(TEXT),
        )),
        Line::from(Span::styled(
            format!("  {size_str} · {mime}"),
            Style::default().fg(DIM),
        )),
        Line::from(""),
        Line::from(Span::styled(keys_hint, Style::default().fg(ACCENT))),
        Line::from(""),
    ];

    f.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Left)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(ACCENT))
                    .title(" Transfer File "),
            ),
        popup,
    );
}

/// FT-AC-02: modal konfirmasi eksplisit untuk file > 100 MB sebelum benar-benar
/// dikirim. Bukan hard block — warning yang menahan sampai user ack [Y/N].
pub(super) fn render_confirm_large_modal(f: &mut Frame, app: &App, area: Rect) {
    let FileTransferUiState::ConfirmLarge(header, _) = &app.file_transfer else { return };

    let mb = header.total_bytes as f64 / 1_048_576.0;
    let popup = centered_rect_abs(64, 10, area);
    f.render_widget(Clear, popup);

    let lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            "FILE BESAR",
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(
            format!("  '{}' — {mb:.1} MB", header.name),
            Style::default().fg(TEXT),
        )),
        Line::from(Span::styled(
            "  File > 100 MB — transfer bisa memakan waktu lama, terutama via Tor.",
            Style::default().fg(WARNING),
        )),
        Line::from(""),
        Line::from(Span::styled(
            "  [Y] Kirim tetap   [N] / [Esc] Batal",
            Style::default().fg(ACCENT),
        )),
        Line::from(""),
    ];

    f.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Left)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(WARNING))
                    .title(" Konfirmasi Kirim "),
            ),
        popup,
    );
}

pub(super) fn render_invite_popup(f: &mut Frame, app: &App, area: Rect) {
    let popup = centered_rect_pct(72, 50, area);
    f.render_widget(Clear, popup);

    let invite = app.keys.as_ref().map(|k| k.invite.clone()).unwrap_or_default();
    let fp = app.keys.as_ref().map(|k| k.fingerprint.clone()).unwrap_or_default();

    // Format invite code: bagi per 44 karakter
    let mut invite_lines: Vec<Line> = Vec::new();
    let chunks_44: Vec<&str> = invite
        .as_bytes()
        .chunks(44)
        .map(|c| std::str::from_utf8(c).unwrap_or(""))
        .collect();
    for chunk in &chunks_44 {
        invite_lines.push(Line::from(Span::styled(
            chunk.to_string(),
            Style::default().fg(ACCENT),
        )));
    }

    let mut text = vec![
        Line::from(Span::styled(
            "Bagikan invite code via channel aman lain:",
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
    ];
    text.extend(invite_lines);
    text.push(Line::from(""));
    text.push(Line::from(Span::styled(
        format!("Fingerprint: {}", format_fingerprint(&fp)),
        Style::default().fg(DIM),
    )));
    // CX (v0.7): service jalan tapi descriptor belum diyakini ter-publish —
    // peer yang memakai invite ini kemungkinan belum bisa menghubungi kita.
    // Katakan jujur, jangan biarkan user mengira koneksi harusnya instan.
    if app.tor_active() && !app.tor_reachable() {
        text.push(Line::from(""));
        text.push(Line::from(Span::styled(
            "Status PUBLISHING: alamat onion sedang dipublikasikan ke jaringan Tor",
            Style::default().fg(DIM),
        )));
        text.push(Line::from(Span::styled(
            "(±1-2 menit). Peer baru bisa menghubungimu setelah status ONLINE.",
            Style::default().fg(DIM),
        )));
    }
    if !app.tor_active() {
        text.push(Line::from(""));
        if app.tor_connecting {
            let elapsed = app.tor_connecting_elapsed_secs().unwrap_or(0);
            text.push(Line::from(Span::styled(
                format!("Sedang LINKING… ({elapsed}s) alamat onion muncul di invite saat status ONLINE."),
                Style::default().fg(DIM),
            )));
            // Bootstrap+launch Tor normalnya 30-60 dtk (jaringan Tor asli, bukan
            // proses lokal) — di atas itu kemungkinan jaringan memblokir/throttle
            // Tor, firewall/antivirus mengganggu, atau jam sistem meleset (Tor
            // menolak konsensus bila clock skew). Surface, jangan biarkan user
            // mengira aplikasi macet tanpa penjelasan.
            if elapsed > 75 {
                text.push(Line::from(Span::styled(
                    "Lebih lama dari normal (30-60 dtk). Cek koneksi internet, firewall/",
                    Style::default().fg(WARNING),
                )));
                text.push(Line::from(Span::styled(
                    "antivirus yang mungkin blokir Tor, dan jam sistem sudah akurat.",
                    Style::default().fg(WARNING),
                )));
            }
        } else {
            text.push(Line::from(Span::styled(
                "(LOCAL saja — mode --offline. Tanpa --offline, invite menyertakan alamat onion global.)",
                Style::default().fg(DIM),
            )));
        }
    }
    text.push(Line::from(""));
    text.push(Line::from(Span::styled(
        "[c] salin ke clipboard   [i] tutup",
        Style::default().fg(DIM).add_modifier(Modifier::ITALIC),
    )));

    f.render_widget(
        Paragraph::new(text)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(ACCENT))
                    .title(" Identitas Saya "),
            )
            .wrap(Wrap { trim: false }),
        popup,
    );
}
