//! Fuzz `contacts::deserialize_contacts` — parser format teks baris-per-baris
//! (`ed noise onion cap nick`) hasil dekripsi file kontak lokal. Bukan jalur
//! kriptografis, tapi tetap layak difuzz: disambiguasi v1/v2 berbasis heuristik
//! panjang/isi field, `splitn`, dan `hex::decode` semuanya rawan edge case pada
//! input arbitrer (multibyte, field kosong, delimiter berulang).
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(s) = std::str::from_utf8(data) {
        let _ = alter::contacts::deserialize_contacts(s);
    }
});
