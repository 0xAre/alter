//! Rendering: splash, auth (unlock/create), unlocking spinner, init, onboard.

use ratatui::layout::Alignment;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};
use ratatui::Frame;

use super::theme::{ACCENT, DIM, ERROR, LOGO, SPINNER, SPINNER_LEN, SUCCESS, TEXT, WARNING};
use super::helpers::{centered_rect_abs, d, k, render_footer};
use super::super::app::App;
use super::super::types::{CreatePhase, Screen};

pub(super) fn render_logo_lines() -> Vec<Line<'static>> {
    LOGO.iter()
        .map(|row| {
            Line::from(Span::styled(
                *row,
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            ))
        })
        .collect()
}

pub(super) fn render_splash(f: &mut Frame, _app: &App) {
    let area = f.area();
    f.render_widget(Clear, area);

    // Logo 6 baris + 1 gap + subtitle 1 + 1 gap + versi 1 = 10 baris total
    let card = centered_rect_abs(50, 10, area);
    let mut lines = render_logo_lines();
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "secure • encrypted • sovereign",
        Style::default().fg(DIM),
    )));
    lines.push(Line::from(""));
    // VER (v0.7): angka polos tanpa wordmark — nomor versi sendirian tidak
    // mengidentifikasi aplikasi (penyamaran v0.6.0 tetap terjaga).
    lines.push(Line::from(Span::styled(
        format!("v{}", crate::VERSION),
        Style::default().fg(DIM),
    )));

    f.render_widget(
        Paragraph::new(lines).alignment(Alignment::Center),
        card,
    );
}

pub(super) fn render_auth(f: &mut Frame, app: &App) {
    let area = f.area();
    f.render_widget(Clear, area);

    let creating = app.screen == Screen::Create;

    // Logo (6) + subtitle (1) + gap (1) + vault label (1) + gap (1)
    // + passphrase field(s) + gap + error/hint = ~14-16 baris
    // Create: tambah baris indikator langkah + status per-field + instruksi.
    let card_h = if creating { 22 } else { 15 };
    let card = centered_rect_abs(52, card_h, area);

    let mut lines = render_logo_lines();
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "secure • encrypted • sovereign",
        Style::default().fg(DIM),
    )));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        if creating { "Buat Identitas Baru" } else { "Local Identity Vault" },
        Style::default().fg(DIM),
    )));
    lines.push(Line::from(""));

    if creating {
        // M6: 4-fase create diisi BERURUTAN (bukan 4 field bebas isi). Alur
        // strictly sequential, jadi nomor langkah & status tiap field bisa
        // diturunkan dari `create_phase` saja — tak perlu state tambahan.
        use CreatePhase::*;
        let step_no = match app.create_phase {
            AlterPass => 1, AlterConfirm => 2, PmPass => 3, PmConfirm => 4,
        };
        lines.push(Line::from(Span::styled(
            format!("Langkah {step_no} dari 4"),
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        )));
        lines.push(Line::from(""));
        // Fase 1 & 2: passphrase utama (slot ALTER)
        lines.push(Line::from(Span::styled("— passphrase utama (rahasia) —", Style::default().fg(DIM))));
        lines.push(create_field("Passphrase", app.pass_input.len(), field_state(step_no, 1)));
        lines.push(create_field("Konfirmasi", app.pass_confirm.len(), field_state(step_no, 2)));
        lines.push(Line::from(""));
        // Fase 3 & 4: PM passphrase
        lines.push(Line::from(Span::styled("— passphrase Password Manager (decoy) —", Style::default().fg(DIM))));
        lines.push(create_field("Passphrase", app.pm_pass_input.len(), field_state(step_no, 3)));
        lines.push(create_field("Konfirmasi", app.pm_pass_confirm.len(), field_state(step_no, 4)));
    } else {
        lines.push(Line::from(Span::styled(
            "Passphrase",
            Style::default().fg(DIM),
        )));
        lines.push(Line::from(Span::styled(
            format!("{}▏", "•".repeat(app.pass_input.len())),
            Style::default().fg(TEXT),
        )));
    }

    lines.push(Line::from(""));
    if let Some(err) = &app.auth_error {
        lines.push(Line::from(Span::styled(
            format!("[!] {err}"),
            Style::default().fg(ERROR),
        )));
    } else if creating {
        // Instruksi spesifik per-langkah — user tahu persis apa yang harus
        // diketik sekarang, bukan sekadar melihat 4 field statis.
        use CreatePhase::*;
        let instr = match app.create_phase {
            AlterPass    => "Ketik passphrase utama (rahasia) → Enter.",
            AlterConfirm => "Ketik ulang passphrase utama untuk konfirmasi → Enter.",
            PmPass       => "Ketik passphrase Password Manager (decoy), harus beda → Enter.",
            PmConfirm    => "Ketik ulang passphrase decoy untuk konfirmasi → Enter.",
        };
        lines.push(Line::from(Span::styled(instr, Style::default().fg(DIM))));
    }

    f.render_widget(
        Paragraph::new(lines).alignment(Alignment::Center),
        card,
    );

    let hint_line = if creating {
        Line::from(vec![d(" "), k("[Enter]"), d(" lanjut   "), k("[Esc]"), d(" keluar")])
    } else {
        Line::from(vec![d(" "), k("[Enter]"), d(" buka   "), k("[Esc]"), d(" keluar")])
    };
    render_footer(f, area, hint_line);
}

/// Status visual satu field pada alur create berurutan.
enum FieldState {
    Done,    // langkah sudah dilewati
    Active,  // langkah yang sedang diisi sekarang
    Pending, // langkah yang belum tercapai
}

/// Turunkan status field ke-`field` (1..=4) dari langkah aktif `current`.
fn field_state(current: u8, field: u8) -> FieldState {
    use std::cmp::Ordering::*;
    match field.cmp(&current) {
        Less => FieldState::Done,
        Equal => FieldState::Active,
        Greater => FieldState::Pending,
    }
}

/// Satu baris field pada layar create dengan penanda status yang jelas:
/// `✓` (selesai), `▸` (aktif, disorot), atau redup (belum). Field selesai
/// SENGAJA tidak menampilkan titik/panjang passphrase (kurangi shoulder-surf);
/// hanya field aktif yang menampilkan titik + kursor sebagai umpan balik ketik.
fn create_field(label: &str, len: usize, state: FieldState) -> Line<'static> {
    match state {
        FieldState::Done => Line::from(vec![
            Span::styled("✓  ", Style::default().fg(SUCCESS)),
            Span::styled(label.to_string(), Style::default().fg(DIM)),
        ]),
        FieldState::Active => {
            let dots: String = "•".repeat(len);
            Line::from(vec![
                Span::styled("▸  ", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
                Span::styled(
                    format!("{label}  "),
                    Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
                ),
                Span::styled(format!("{dots}▏"), Style::default().fg(ACCENT)),
            ])
        }
        FieldState::Pending => Line::from(vec![
            Span::styled("   ", Style::default()),
            Span::styled(label.to_string(), Style::default().fg(DIM)),
        ]),
    }
}

/// Spinner generik untuk fase KDF berat di background thread (spawn_blocking)
/// — dipakai oleh unlock, registrasi, dan migrasi vault. Satu implementasi
/// dijaga sinkron dengan `tick_count` supaya animasi terlihat responsif;
/// tanpa ini (dipanggil langsung di key handler) render loop freeze total.
fn render_kdf_spinner(f: &mut Frame, app: &App, headline: &str, detail: &str) {
    let area = f.area();
    f.render_widget(Clear, area);

    let card = centered_rect_abs(44, 7, area);
    f.render_widget(Clear, card);

    let spinner = SPINNER[(app.tick_count % SPINNER_LEN) as usize];
    let lines = vec![
        Line::from(""),
        Line::from(vec![
            Span::styled(
                format!("  {} ", spinner),
                Style::default().fg(ACCENT),
            ),
            Span::styled(
                headline.to_string(),
                Style::default().fg(TEXT),
            ),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            format!("  {detail}"),
            Style::default().fg(DIM),
        )),
        Line::from(""),
    ];

    f.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(DIM))
                .title(Span::styled(" ◆ ", Style::default().fg(ACCENT))),
        ),
        card,
    );
}

pub(super) fn render_unlocking(f: &mut Frame, app: &App) {
    render_kdf_spinner(f, app, "Membuka vault…", "Menurunkan kunci (Argon2id), harap tunggu.");
}

/// Registrasi vault baru: 2x Argon2id (slot ALTER + slot PM) berjalan di
/// background thread — sama pola dengan `render_unlocking`.
pub(super) fn render_creating(f: &mut Frame, app: &App) {
    render_kdf_spinner(f, app, "Membuat vault…", "Menurunkan 2 kunci (Argon2id), harap tunggu.");
}

/// Migrasi vault v1/v2 -> v3: sama beban KDF dengan `render_creating`.
pub(super) fn render_migrating(f: &mut Frame, app: &App) {
    render_kdf_spinner(f, app, "Memigrasikan vault…", "Menurunkan 2 kunci (Argon2id), harap tunggu.");
}

pub(super) fn render_init(f: &mut Frame, app: &App) {
    use super::theme::SUCCESS;
    let area = f.area();
    f.render_widget(Clear, area);

    let card = centered_rect_abs(52, 11, area);

    let (step_text, step_style) = match app.init_step {
        1 => ("Unlocking identity...",          Style::default().fg(TEXT)),
        2 => ("Deriving session keys...",        Style::default().fg(TEXT)),
        3 => ("Establishing secure transport...", Style::default().fg(TEXT)),
        _ => ("Runtime ready.",                  Style::default().fg(SUCCESS)),
    };

    let mut lines = render_logo_lines();
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "secure • encrypted • sovereign",
        Style::default().fg(DIM),
    )));
    lines.push(Line::from(""));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(step_text, step_style)));

    f.render_widget(
        Paragraph::new(lines).alignment(Alignment::Center),
        card,
    );
}

pub(super) fn render_onboard(f: &mut Frame, _app: &App) {
    let area = f.area();
    f.render_widget(Clear, area);

    let card = centered_rect_abs(58, 20, area);

    let mut lines = render_logo_lines();
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Selamat datang",
        Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Baca sebelum mulai — aplikasi ini berbeda:",
        Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled("  ●  ", Style::default().fg(ACCENT)),
        Span::styled("Kedua pihak harus online bersamaan.", Style::default().fg(TEXT)),
    ]));
    lines.push(Line::from(vec![
        Span::styled("       ", Style::default()),
        Span::styled("Tidak ada notifikasi, tidak ada pesan offline.", Style::default().fg(DIM)),
    ]));
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled("  ●  ", Style::default().fg(ACCENT)),
        Span::styled("Pesan tidak tersimpan di mana pun.", Style::default().fg(TEXT)),
    ]));
    lines.push(Line::from(vec![
        Span::styled("       ", Style::default()),
        Span::styled("Begitu sesi ditutup, pesan tidak bisa dibaca kembali.", Style::default().fg(DIM)),
    ]));
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled("  ●  ", Style::default().fg(ACCENT)),
        Span::styled("Reconnect = sesi baru.", Style::default().fg(TEXT)),
    ]));
    lines.push(Line::from(vec![
        Span::styled("       ", Style::default()),
        Span::styled("Koneksi terputus tidak bisa dilanjutkan.", Style::default().fg(DIM)),
    ]));
    lines.push(Line::from(""));
    lines.push(Line::from(vec![
        Span::styled("  ●  ", Style::default().fg(WARNING)),
        Span::styled("Deniability butuh volume terenkripsi.", Style::default().fg(TEXT)),
    ]));
    lines.push(Line::from(vec![
        Span::styled("       ", Style::default()),
        Span::styled(
            "Simpan folder data di disk/partisi terenkripsi (LUKS, VeraCrypt,",
            Style::default().fg(DIM),
        ),
    ]));
    lines.push(Line::from(vec![
        Span::styled("       ", Style::default()),
        Span::styled(
            "FileVault, BitLocker) — state Tor & vault menyisakan jejak.",
            Style::default().fg(DIM),
        ),
    ]));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Ini bukan keterbatasan — ini memang dirancang begitu.",
        Style::default().fg(DIM).add_modifier(Modifier::ITALIC),
    )));

    f.render_widget(
        Paragraph::new(lines).alignment(Alignment::Left),
        card,
    );

    render_footer(
        f,
        area,
        // VER (v0.7): versi di footer onboarding — angka polos tanpa wordmark.
        Line::from(vec![
            d(" "),
            k("[Tombol apa pun]"),
            d(" lanjut ke aplikasi"),
            Span::styled(format!("   ·   v{}", crate::VERSION), Style::default().fg(DIM)),
        ]),
    );
}
