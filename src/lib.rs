//! Library crate root — semua logika aplikasi ALTER hidup di sini.
//!
//! `main.rs` (binary `alter`) hanya CLI parsing + wiring di atas modul ini.
//! Struktur lib+bin ini juga membuka jalan fuzz targets (`fuzz/`) untuk
//! memanggil fungsi parsing internal secara langsung tanpa melalui binary.

pub mod contacts;
pub mod crypto;
pub mod error;
pub mod identity;
pub mod platform;
pub mod session;
pub mod transport;
pub mod tui;
