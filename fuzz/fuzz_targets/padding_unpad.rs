//! Fuzz `crypto::padding::unpad` — dijalankan pada SETIAP plaintext hasil
//! dekripsi Noise sebelum dilihat kode aplikasi manapun (session/mod.rs).
//! Peer jahat mengontrol byte-byte ini sepenuhnya (walau harus lolos AEAD
//! auth dulu); fungsi ini wajib fail-closed (Err) tanpa panic/OOB read untuk
//! buffer arbitrer apa pun, termasuk yang lebih pendek dari 2 byte atau
//! dengan length-prefix yang menunjuk di luar batas buffer.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = alter::crypto::padding::unpad(data);
});
