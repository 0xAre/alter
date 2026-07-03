//! FT-01: render gambar inline di terminal via viuer.
//!
//! Dipanggil SETELAH terminal.draw() — viuer menulis escape code langsung ke
//! terminal, bukan via ratatui widget system. Kitty → Sixel → half-block fallback.
//!
//! LEAK-1: decode & render dilakukan SEPENUHNYA di memori. Tidak ada file
//! sementara di disk (dulu memakai `tempfile::NamedTempFile` yang menulis plaintext
//! gambar ke `%TEMP%`/`/tmp` dan bisa dipulihkan forensik) — anti-forensik.

/// Render bytes gambar ke terminal di posisi kursor saat ini.
/// `max_width`: lebar terminal dalam kolom karakter.
/// Dipanggil dari event loop utama (mod.rs) setelah LeaveAlternateScreen.
pub fn render_image_inline(data: &[u8], max_width: u16) {
    // Decode dari memori (format dideteksi otomatis dari magic bytes).
    let Ok(img) = image::load_from_memory(data) else { return };
    let cfg = viuer::Config {
        width: Some(max_width as u32),
        absolute_offset: false,
        ..Default::default()
    };
    let _ = viuer::print(&img, &cfg);
    // `img` (pixel plaintext) di-drop & dibebaskan di sini — tetap di RAM, tidak
    // pernah menyentuh disk. Zeroize buffer sumber ditangani di pemanggil (ZERO-5).
}
