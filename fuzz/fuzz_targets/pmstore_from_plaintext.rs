//! Fuzz `identity::pm::PmStore::from_plaintext` — jalur deserialisasi vault
//! Password Manager (slot A) setelah dekripsi ChaCha20Poly1305. Fungsi ini
//! didesain never-fail (fallback ke `PmStore::default()` pada input corrupt,
//! lihat test `from_corrupt_plaintext_returns_default`); fuzz target ini
//! menjaga invarian itu tetap benar dan bebas panic untuk SEMUA panjang
//! buffer (bukan cuma kasus yang sudah tercakup unit test manual).
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = alter::identity::pm::PmStore::from_plaintext(data);
});
