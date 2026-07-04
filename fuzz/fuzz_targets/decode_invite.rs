//! Fuzz `contacts::decode_invite` — parser invite code (base64 + split '@' +
//! panjang raw 96/64 byte) yang menerima input dari clipboard/paste user,
//! sepenuhnya tak terpercaya. Tujuan: tidak ada panic pada input arbitrer.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(s) = std::str::from_utf8(data) {
        let _ = alter::contacts::decode_invite(s);
    }
});
