# Fuzz targets — ALTER

4 target sesuai catatan audit P2 (parser yang menerima input tak terpercaya):

| Target | Fungsi | Kenapa |
|---|---|---|
| `decode_invite` | `contacts::decode_invite` | Parse invite code dari clipboard/paste user — base64 + panjang variabel. |
| `deserialize_contacts` | `contacts::deserialize_contacts` | Parser teks baris-per-baris file kontak lokal setelah dekripsi. |
| `padding_unpad` | `crypto::padding::unpad` | Jalan di SETIAP plaintext hasil dekripsi Noise — peer jahat kontrol byte ini (setelah lolos AEAD auth). |
| `pmstore_from_plaintext` | `identity::pm::PmStore::from_plaintext` | Deserialisasi vault Password Manager slot A, didesain never-fail. |

## Menjalankan

`cargo-fuzz` butuh toolchain **nightly** dan libFuzzer (sanitizer coverage) —
dukungan Windows-MSVC untuk libFuzzer historically bermasalah (linking).
Jalankan dari **WSL/Linux** atau CI Linux runner:

```bash
rustup toolchain install nightly
cargo install cargo-fuzz
cargo +nightly fuzz run decode_invite
cargo +nightly fuzz run deserialize_contacts
cargo +nightly fuzz run padding_unpad
cargo +nightly fuzz run pmstore_from_plaintext
```

Beri durasi/batas eksplisit untuk run singkat (mis. CI smoke test):

```bash
cargo +nightly fuzz run padding_unpad -- -max_total_time=60
```

## Struktur

`fuzz/` adalah crate terpisah (`[workspace] members = ["."]` di
`fuzz/Cargo.toml`) — TIDAK ikut ter-build oleh `cargo build`/`cargo test` di
root, dependency-nya (`libfuzzer-sys`) tidak pernah masuk binary rilis `alter`.
Fungsi yang difuzz sengaja dibuat `pub` di crate `alter` (lib) — lihat
`src/lib.rs` — meski beberapa (mis. `deserialize_contacts`) tidak dipakai
dari luar modulnya sendiri di luar konteks fuzzing.

## Menambah corpus seed

Taruh contoh input valid di `fuzz/corpus/<target>/` (dibuat otomatis saat run
pertama) untuk mempercepat konvergensi coverage — mis. invite code v2 asli
untuk `decode_invite`.
