//! LEAK-2: penyalinan clipboard yang aman.
//!
//! - Semua salinan dikecualikan dari clipboard history/cloud (Windows Win+V &
//!   Cloud Clipboard, macOS Universal Clipboard, manajer clipboard Linux) lewat
//!   hint arboard per-platform.
//! - RAHASIA (password, backup code, username) di-auto-clear setelah timeout dan
//!   saat panic-wipe, sehingga tidak menetap di clipboard sistem tanpa batas.

use zeroize::Zeroizing;

use super::app::App;

/// Lama rahasia dibiarkan di clipboard sebelum dibersihkan (tick 100ms → 30 dtk).
const CLEAR_AFTER_TICKS: u64 = 300;

/// Set teks ke clipboard, dikecualikan dari history/cloud bila didukung platform.
fn set_excluded(text: String) -> Result<(), arboard::Error> {
    let mut cb = arboard::Clipboard::new()?;
    #[cfg(windows)]
    {
        use arboard::SetExtWindows;
        cb.set().exclude_from_history().exclude_from_cloud().text(text)
    }
    #[cfg(target_os = "macos")]
    {
        use arboard::SetExtApple;
        cb.set().exclude_from_history().text(text)
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use arboard::SetExtLinux;
        cb.set().exclude_from_history().text(text)
    }
    #[cfg(not(any(windows, unix)))]
    {
        cb.set_text(text)
    }
}

/// Salin RAHASIA (password/username/backup code): history-excluded + auto-clear.
pub(super) fn copy_secret(app: &mut App, text: String, label: &str) {
    match set_excluded(text.clone()) {
        Ok(()) => {
            app.clipboard_owned = Some(Zeroizing::new(text));
            app.clipboard_clear_at = Some(app.tick_count + CLEAR_AFTER_TICKS);
            app.set_notif_success(format!("[✓] {label} disalin (auto-hapus 30 dtk)"));
        }
        Err(_) => app.set_notif_warn("Clipboard tidak tersedia"),
    }
}

/// Salin data NON-rahasia yang tetap sensitif-metadata (invite): history-excluded,
/// tanpa auto-clear (user butuh waktu mem-paste ke kontak).
pub(super) fn copy_public(app: &mut App, text: String, label: &str) {
    match set_excluded(text) {
        Ok(()) => app.set_notif_success(format!("[✓] {label} disalin ke clipboard")),
        Err(_) => app.set_notif_warn("Clipboard tak tersedia — salin manual"),
    }
}

/// Dipanggil tiap tick: bersihkan clipboard bila deadline tercapai.
pub(super) fn tick_autoclear(app: &mut App) {
    if let Some(at) = app.clipboard_clear_at {
        if app.tick_count >= at {
            clear_owned(app, false);
        }
    }
}

/// Bersihkan clipboard bila kita masih pemiliknya. `force=true` (panic-wipe)
/// membersihkan tanpa syarat; `force=false` (auto-clear) hanya menimpa bila isi
/// clipboard masih persis rahasia kita — agar tidak menghapus copy lain user.
pub(super) fn clear_owned(app: &mut App, force: bool) {
    if let Some(owned) = app.clipboard_owned.take() {
        if let Ok(mut cb) = arboard::Clipboard::new() {
            let still_ours = cb.get_text().map(|c| c == *owned).unwrap_or(false);
            if force || still_ours {
                let _ = cb.clear();
            }
        }
    }
    app.clipboard_clear_at = None;
}
