//! Library crate root — semua logika aplikasi ALTER hidup di sini.
//!
//! `main.rs` (binary `alter`) hanya CLI parsing + wiring di atas modul ini.
//! Struktur lib+bin ini juga membuka jalan fuzz targets (`fuzz/`) untuk
//! memanggil fungsi parsing internal secara langsung tanpa melalui binary.

/// VER (v0.7): versi rilis — sumber tunggal, diturunkan compile-time dari
/// `Cargo.toml`. Semua tampilan versi (CLI, TUI) WAJIB merujuk konstanta ini;
/// jangan pernah hardcode angka versi di tempat lain (drift mustahil).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub mod contacts;
pub mod crypto;
pub mod error;
pub mod identity;
pub mod platform;
pub mod session;
pub mod transport;
pub mod tui;
