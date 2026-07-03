//! SEC-06/SEC-14: Pluggable Transport runtime detection.
//!
//! M3 (SEC-06): deteksi `obfs4proxy` di PATH saat startup.
//! M5 (SEC-14): tambah deteksi `lyrebird` sebagai prioritas utama.
//!
//! Lyrebird adalah fork aktif dari obfs4proxy yang dikelola Tor Project
//! (obfs4proxy sendiri sudah tidak aktif dikembangkan sejak 2023).
//! ALTER mendeteksi lyrebird lebih dulu; obfs4proxy sebagai fallback.
//!
//! Strategy (R-02 resolved): runtime detection — binary ALTER tetap kecil;
//! user yang butuh PT cukup install `lyrebird` atau `obfs4proxy` secara terpisah.

use std::path::PathBuf;

/// Status ketersediaan pluggable transport binary di sistem.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Obfs4Status {
    /// lyrebird atau obfs4proxy ditemukan di PATH — path ke binary disimpan.
    Available(PathBuf),
    /// Tidak ditemukan — ALTER jalan dengan Tor biasa (tanpa obfuscation).
    NotFound,
}

impl Obfs4Status {
    #[allow(dead_code)]
    pub fn is_available(&self) -> bool {
        matches!(self, Obfs4Status::Available(_))
    }

    /// Label singkat untuk badge TUI.
    ///
    /// NET-2 (PENTING): pluggable transport hanya TERDETEKSI di sistem — ALTER
    /// BELUM merutekan traffic Tor melaluinya (integrasi PT ke arti = pekerjaan
    /// v2). Karena itu badge WAJIB menyatakan "nonaktif": menampilkan
    /// "lyrebird"/"obfs4" seolah aktif akan memberi rasa aman palsu bahwa koneksi
    /// tersamarkan dari DPI, padahal Tor masih polos dan dapat dideteksi.
    pub fn badge_label(&self) -> &'static str {
        match self {
            Obfs4Status::Available(_) => " ⚠ PT nonaktif ",
            Obfs4Status::NotFound => "",
        }
    }
}

/// Cari pluggable transport binary di PATH sistem.
///
/// Urutan prioritas: lyrebird (aktif dikembangkan) → obfs4proxy (legacy fallback).
/// Dipanggil sekali saat startup — hasilnya di-cache di `App.obfs4_status`.
pub fn detect() -> Obfs4Status {
    let (lyrebird, obfs4proxy) = if cfg!(windows) {
        ("lyrebird.exe", "obfs4proxy.exe")
    } else {
        ("lyrebird", "obfs4proxy")
    };

    let path_var = match std::env::var_os("PATH") {
        Some(p) => p,
        None => return Obfs4Status::NotFound,
    };

    let dirs: Vec<_> = std::env::split_paths(&path_var).collect();

    // Prioritas 1: lyrebird
    for dir in &dirs {
        let candidate = dir.join(lyrebird);
        if candidate.is_file() {
            return Obfs4Status::Available(candidate);
        }
    }

    // Prioritas 2: obfs4proxy (legacy)
    for dir in &dirs {
        let candidate = dir.join(obfs4proxy);
        if candidate.is_file() {
            return Obfs4Status::Available(candidate);
        }
    }

    Obfs4Status::NotFound
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_returns_a_status() {
        let status = detect();
        let label = status.badge_label();
        // NET-2: badge harus jujur — "nonaktif" bila terdeteksi, atau kosong.
        assert!(label == " ⚠ PT nonaktif " || label.is_empty());
    }

    #[test]
    fn not_found_is_not_available() {
        assert!(!Obfs4Status::NotFound.is_available());
    }

    #[test]
    fn available_badge_says_inactive() {
        // NET-2: PT terdeteksi tapi belum dipakai → badge menyatakan nonaktif,
        // apa pun binernya (lyrebird/obfs4proxy) — tidak boleh terlihat "aktif".
        let s = Obfs4Status::Available(PathBuf::from("/usr/bin/lyrebird"));
        assert_eq!(s.badge_label(), " ⚠ PT nonaktif ");
        assert!(s.is_available());
        let s2 = Obfs4Status::Available(PathBuf::from("/usr/bin/obfs4proxy"));
        assert_eq!(s2.badge_label(), " ⚠ PT nonaktif ");
        assert!(s2.is_available());
    }
}
