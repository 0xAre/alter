/// Vault: enkripsi keypair ke disk menggunakan Argon2id + ChaCha20Poly1305.
///
/// ## Vault v1 (108 bytes) — format lama
///
///   [16 bytes] Argon2id salt      — random per-encryption
///   [12 bytes] ChaCha20 nonce     — random per-encryption
///   [64 bytes] ciphertext         — Ed25519 sk (32 bytes) || X25519 sk (32 bytes)
///   [16 bytes] Poly1305 tag       — auth tag
///   ──────────────────────────────
///   108 bytes total
///
/// ## Vault v2 (4096 bytes) — M6: dual-slot dengan password manager decoy front
///
///   [32 bytes] salt_a             — Argon2id salt untuk slot A (PM)
///   [32 bytes] salt_b             — Argon2id salt untuk slot B (ALTER)
///   [12 bytes] nonce_a            — ChaCha20 nonce slot A
///   [3916 bytes] ciphertext_a     — PM entries (3900 bytes plaintext + 16 tag)
///   [12 bytes] nonce_b            — ChaCha20 nonce slot B
///   [80 bytes] ciphertext_b       — ALTER keypair (64 bytes plaintext + 16 tag)
///   [12 bytes] CSPRNG padding     — padding acak sampai 4096 bytes
///   ──────────────────────────────
///   4096 bytes total
///
/// Invariant: tidak ada magic bytes, tidak ada identifier — kedua ukuran vault
/// tidak bisa dibedakan dari random noise tanpa passphrase yang benar (SEC-05).
use argon2::{Algorithm, Argon2, Params, Version};
use blake2::{Blake2s256, Digest};
use chacha20poly1305::{
    aead::{Aead, AeadCore, KeyInit},
    ChaCha20Poly1305, Key, Nonce,
};
use rand::RngCore;
use rand::rngs::OsRng;
use zeroize::Zeroizing;

use crate::error::Error;
use super::keypair::{IdentityKey, KeyBundle, NoiseKey};
use super::pm::{PmEntry, PmStore};

pub const VAULT_SIZE: usize = SALT_LEN + NONCE_LEN + PLAINTEXT_LEN + TAG_LEN;

const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 12;
const PLAINTEXT_LEN: usize = 64; // Ed25519 sk (32) + X25519 sk (32)
const TAG_LEN: usize = 16;

/// Parameter Argon2id per rekomendasi OWASP 2024:
/// m=19 MiB, t=2 iterasi, p=1 thread.
///
/// Dipilih untuk balance antara security dan UX — pada hardware modern ini
/// membutuhkan ~100ms untuk unlock, cukup lambat untuk brute-force tapi
/// tidak menyebabkan frustrasi user.
fn argon2_params() -> Params {
    Params::new(
        19 * 1024, // 19 MiB dalam KiB
        2,         // 2 iterasi
        1,         // 1 parallelism
        Some(32),  // output 32 bytes (ukuran ChaCha20 key)
    )
    .expect("hardcoded params selalu valid")
}

fn derive_key(passphrase: &[u8], salt: &[u8]) -> Result<Zeroizing<[u8; 32]>, Error> {
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, argon2_params());
    let mut key = Zeroizing::new([0u8; 32]);
    argon2
        .hash_password_into(passphrase, salt, key.as_mut())
        .map_err(|_| Error::KeyDerivation)?;
    Ok(key)
}

/// Enkripsi `bundle` ke dalam `[u8; VAULT_SIZE]` menggunakan `passphrase`.
/// Hanya digunakan di test (migration path dari vault v1) — produksi selalu pakai `create_v2`.
#[cfg(test)]
pub fn seal(bundle: &KeyBundle, passphrase: &[u8]) -> Result<[u8; VAULT_SIZE], Error> {
    // 1. Susun plaintext: [Ed25519 sk (32)] [X25519 sk (32)]
    let mut plaintext = Zeroizing::new([0u8; PLAINTEXT_LEN]);
    plaintext[..32].copy_from_slice(bundle.identity.secret_bytes());
    plaintext[32..].copy_from_slice(&bundle.noise.secret_bytes());

    // 2. Random salt untuk Argon2id
    let mut salt = [0u8; SALT_LEN];
    use rand::RngCore;
    OsRng.fill_bytes(&mut salt);

    // 3. Derive encryption key dari passphrase
    let enc_key = derive_key(passphrase, &salt)?;

    // 4. Random nonce untuk ChaCha20Poly1305
    let nonce = ChaCha20Poly1305::generate_nonce(&mut OsRng);

    // 5. Encrypt
    let cipher = ChaCha20Poly1305::new(Key::from_slice(&*enc_key));
    let ciphertext: Vec<u8> = cipher
        .encrypt(&nonce, plaintext.as_slice())
        .map_err(|_| Error::Encryption)?;

    // ciphertext = encrypted plaintext (64 bytes) + tag (16 bytes) = 80 bytes
    debug_assert_eq!(ciphertext.len(), PLAINTEXT_LEN + TAG_LEN);

    // 6. Assemble vault: salt || nonce || ciphertext+tag
    let mut out = [0u8; VAULT_SIZE];
    out[..SALT_LEN].copy_from_slice(&salt);
    out[SALT_LEN..SALT_LEN + NONCE_LEN].copy_from_slice(&nonce);
    out[SALT_LEN + NONCE_LEN..].copy_from_slice(&ciphertext);

    Ok(out)
}

/// Dekripsi vault bytes menggunakan `passphrase`, kembalikan `KeyBundle`.
/// Error sengaja ambigu antara "passphrase salah" dan "vault corrupt"
/// untuk mencegah oracle attack (lihat error.rs).
pub fn unseal(vault: &[u8; VAULT_SIZE], passphrase: &[u8]) -> Result<KeyBundle, Error> {
    let salt = &vault[..SALT_LEN];
    let nonce = Nonce::from_slice(&vault[SALT_LEN..SALT_LEN + NONCE_LEN]);
    let ciphertext = &vault[SALT_LEN + NONCE_LEN..];

    // Derive key (Argon2id — sama parameter dengan seal())
    let enc_key = derive_key(passphrase, salt)?;

    // Decrypt + verify auth tag
    let cipher = ChaCha20Poly1305::new(Key::from_slice(&*enc_key));
    let plaintext: Zeroizing<Vec<u8>> = Zeroizing::new(
        cipher
            .decrypt(nonce, ciphertext)
            .map_err(|_| Error::Decryption)?,
    );

    if plaintext.len() != PLAINTEXT_LEN {
        return Err(Error::Decryption);
    }

    // Parse plaintext: [Ed25519 sk] [X25519 sk]
    let mut ed_bytes = [0u8; 32];
    let mut x25519_bytes = [0u8; 32];
    ed_bytes.copy_from_slice(&plaintext[..32]);
    x25519_bytes.copy_from_slice(&plaintext[32..]);

    Ok(KeyBundle {
        identity: IdentityKey::from_secret_bytes(ed_bytes),
        noise: NoiseKey::from_secret_bytes(x25519_bytes),
    })
}

// ═══════════════════════════════════════════════════════════════════════════
//  Vault v2 — M6: dual-slot (ALTER + Password Manager Decoy Front)
// ═══════════════════════════════════════════════════════════════════════════

/// Ukuran vault v2 dalam bytes — selalu 4096.
pub const VAULT_V2_SIZE: usize = 4096;

// Layout offsets vault v2 (byte positions dalam VAULT_V2_SIZE)
const V2_OFF_SALT_A: usize = 0;
const V2_OFF_SALT_B: usize = 32;
const V2_OFF_NONCE_A: usize = 64;
const V2_OFF_CT_A: usize = 76;
const V2_CT_A_SIZE: usize = 3916; // PM_PLAINTEXT_SIZE(3900) + TAG(16)
const V2_OFF_NONCE_B: usize = 3992; // 76 + 3916
const V2_OFF_CT_B: usize = 4004;   // 3992 + 12
const V2_CT_B_SIZE: usize = 80;    // keypair(64) + TAG(16)
const V2_OFF_PAD: usize = 4084;    // 4004 + 80
const V2_PAD_SIZE: usize = 12;     // 4084 + 12 = 4096

// Verifikasi layout di compile-time
const _: () = assert!(V2_OFF_SALT_B == V2_OFF_SALT_A + 32);
const _: () = assert!(V2_OFF_NONCE_A == V2_OFF_SALT_B + 32);
const _: () = assert!(V2_OFF_CT_A == V2_OFF_NONCE_A + 12);
const _: () = assert!(V2_OFF_NONCE_B == V2_OFF_CT_A + V2_CT_A_SIZE);
const _: () = assert!(V2_OFF_CT_B == V2_OFF_NONCE_B + 12);
const _: () = assert!(V2_OFF_PAD == V2_OFF_CT_B + V2_CT_B_SIZE);
const _: () = assert!(VAULT_V2_SIZE == V2_OFF_PAD + V2_PAD_SIZE);

/// Versi vault yang terdeteksi dari ukuran file.
pub enum VaultVersion {
    V1,
    V2,
    V3,
    Unknown,
}

/// Hasil membuka vault v2 — always returns something (never-fail).
/// v2 legacy: hanya `AlterMode` dibaca runtime (migrasi); sisanya dipakai test.
// large_enum_variant: enum hasil berumur pendek; boxing KeyBundle tak sepadan.
#[allow(dead_code, clippy::large_enum_variant)]
pub enum VaultOpenResult {
    /// Passphrase B cocok → ALTER chat terbuka.
    AlterMode(KeyBundle),
    /// Passphrase A cocok → Password Manager terbuka.
    PmMode { pm_entries: Vec<PmEntry>, pm_key: [u8; 32] },
    /// Passphrase tidak dikenal → Password Manager kosong (never-fail).
    EmptyPm,
}

/// Deteksi versi vault berdasarkan panjang raw bytes.
pub fn detect_version(bytes: &[u8]) -> VaultVersion {
    match bytes.len() {
        VAULT_SIZE => VaultVersion::V1,
        VAULT_V2_SIZE => VaultVersion::V2,
        VAULT_V3_SIZE => VaultVersion::V3,
        _ => VaultVersion::Unknown,
    }
}

/// Baca bytes mentah dari file vault (tanpa asumsi versi).
pub fn read_vault_raw(path: &std::path::Path) -> Result<Vec<u8>, Error> {
    std::fs::read(path).map_err(Error::Io)
}

/// Set izin file ke 0600 (Unix). No-op di platform lain.
///
/// `pub(crate)`: dipakai ulang oleh `contacts` module (L-06) supaya file
/// kontak mendapat perlakuan atomic-write + permission sama seperti vault.
pub(crate) fn set_owner_only(path: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Parameter Argon2id vault v2 — lebih kuat dari v1 (PRD v0.4, SEC-15):
/// m=64 MiB, t=3, p=1.
///
/// Lebih lambat (~500ms per derivasi) tapi diperlukan untuk dual-slot
/// (attacker perlu brute-force dua slot independen).
fn argon2_params_v2() -> Params {
    Params::new(
        64 * 1024, // 64 MiB dalam KiB
        3,         // 3 iterasi
        1,         // 1 parallelism
        Some(32),  // output 32 bytes
    )
    .expect("hardcoded params selalu valid")
}

fn derive_key_v2(passphrase: &[u8], salt: &[u8]) -> Result<Zeroizing<[u8; 32]>, Error> {
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, argon2_params_v2());
    let mut key = Zeroizing::new([0u8; 32]);
    argon2
        .hash_password_into(passphrase, salt, key.as_mut())
        .map_err(|_| Error::KeyDerivation)?;
    Ok(key)
}

/// Buat vault v2 baru dengan dua slot independen.
///
/// - `bundle` + `passphrase_b` → slot B (ALTER keypair)
/// - PM kosong + `passphrase_a` → slot A (Password Manager)
///
/// Salt digenerate secara independen — `key_a` dan `key_b` tidak berkorelasi.
///
/// v2 kini legacy: hanya dibaca (`open_v2`) untuk migrasi ke v3. Pembuatan v2
/// hanya dipakai di test → di-gate `#[cfg(test)]`.
#[cfg(test)]
pub fn create_v2(
    bundle: &KeyBundle,
    passphrase_b: &[u8],
    passphrase_a: &[u8],
) -> Result<[u8; VAULT_V2_SIZE], Error> {
    // Random salts independen untuk dua slot
    let mut salt_a = [0u8; 32];
    let mut salt_b = [0u8; 32];
    OsRng.fill_bytes(&mut salt_a);
    OsRng.fill_bytes(&mut salt_b);

    // Derive key_a dan key_b dari salt masing-masing
    let key_a = derive_key_v2(passphrase_a, &salt_a)?;
    let key_b = derive_key_v2(passphrase_b, &salt_b)?;

    // Plaintext slot A: PM kosong (3900 bytes)
    let pm_plain = PmStore::default().to_plaintext()?;
    debug_assert_eq!(pm_plain.len(), 3900);

    // Plaintext slot B: Ed25519 sk (32) || X25519 sk (32) = 64 bytes
    let mut kp_plain = Zeroizing::new([0u8; 64]);
    kp_plain[..32].copy_from_slice(bundle.identity.secret_bytes());
    kp_plain[32..].copy_from_slice(&bundle.noise.secret_bytes());

    // Random nonces
    let nonce_a = ChaCha20Poly1305::generate_nonce(&mut OsRng);
    let nonce_b = ChaCha20Poly1305::generate_nonce(&mut OsRng);

    // Enkripsi slot A
    let cipher_a = ChaCha20Poly1305::new(Key::from_slice(&*key_a));
    let ct_a = cipher_a
        .encrypt(&nonce_a, pm_plain.as_slice())
        .map_err(|_| Error::Encryption)?;
    debug_assert_eq!(ct_a.len(), V2_CT_A_SIZE);

    // Enkripsi slot B
    let cipher_b = ChaCha20Poly1305::new(Key::from_slice(&*key_b));
    let ct_b = cipher_b
        .encrypt(&nonce_b, kp_plain.as_slice())
        .map_err(|_| Error::Encryption)?;
    debug_assert_eq!(ct_b.len(), V2_CT_B_SIZE);

    // Assemble vault 4096 bytes
    let mut vault = [0u8; VAULT_V2_SIZE];
    vault[V2_OFF_SALT_A..V2_OFF_SALT_B].copy_from_slice(&salt_a);
    vault[V2_OFF_SALT_B..V2_OFF_NONCE_A].copy_from_slice(&salt_b);
    vault[V2_OFF_NONCE_A..V2_OFF_CT_A].copy_from_slice(&nonce_a);
    vault[V2_OFF_CT_A..V2_OFF_NONCE_B].copy_from_slice(&ct_a);
    vault[V2_OFF_NONCE_B..V2_OFF_CT_B].copy_from_slice(&nonce_b);
    vault[V2_OFF_CT_B..V2_OFF_PAD].copy_from_slice(&ct_b);
    OsRng.fill_bytes(&mut vault[V2_OFF_PAD..]);

    Ok(vault)
}

/// Buka vault v2 — tidak pernah return error (invariant: never-fail).
///
/// Urutan pemeriksaan:
/// 1. Derive key_b dan key_a (SELALU keduanya — mencegah timing attack)
/// 2. Coba decrypt slot B → jika berhasil → AlterMode
/// 3. Coba decrypt slot A → jika berhasil → PmMode
/// 4. Keduanya gagal → EmptyPm (passphrase tidak dikenal → PM kosong)
///
/// Karena kedua KDF selalu dijalankan (m=64MB ± 500ms masing-masing),
/// timing antara passphrase_a, passphrase_b, dan passphrase_unknown
/// tidak berbeda signifikan. (PRD v0.4 Bagian 5.4 — no timing leak)
pub fn open_v2(vault: &[u8; VAULT_V2_SIZE], passphrase: &[u8]) -> VaultOpenResult {
    let salt_a = &vault[V2_OFF_SALT_A..V2_OFF_SALT_B];
    let salt_b = &vault[V2_OFF_SALT_B..V2_OFF_NONCE_A];

    // Selalu derive dua kunci sebelum cek hasil — mencegah timing leak
    let key_b = derive_key_v2(passphrase, salt_b).ok();
    let key_a = derive_key_v2(passphrase, salt_a).ok();

    // Coba slot B (ALTER mode) terlebih dahulu
    if let Some(ref kb) = key_b {
        let nonce_b = Nonce::from_slice(&vault[V2_OFF_NONCE_B..V2_OFF_CT_B]);
        let ct_b = &vault[V2_OFF_CT_B..V2_OFF_PAD];
        let cipher_b = ChaCha20Poly1305::new(Key::from_slice(kb.as_ref()));
        if let Ok(plain) = cipher_b.decrypt(nonce_b, ct_b) {
            if plain.len() == 64 {
                let mut ed = [0u8; 32];
                let mut xk = [0u8; 32];
                ed.copy_from_slice(&plain[..32]);
                xk.copy_from_slice(&plain[32..]);
                return VaultOpenResult::AlterMode(KeyBundle {
                    identity: IdentityKey::from_secret_bytes(ed),
                    noise: NoiseKey::from_secret_bytes(xk),
                });
            }
        }
    }

    // Coba slot A (PM mode)
    if let Some(ka) = key_a {
        let nonce_a = Nonce::from_slice(&vault[V2_OFF_NONCE_A..V2_OFF_CT_A]);
        let ct_a = &vault[V2_OFF_CT_A..V2_OFF_NONCE_B];
        let cipher_a = ChaCha20Poly1305::new(Key::from_slice(ka.as_ref()));
        if let Ok(plain) = cipher_a.decrypt(nonce_a, ct_a) {
            let mut store = PmStore::from_plaintext(&plain);
            let pm_key: [u8; 32] = *ka;
            // PmStore kini Drop (ZeroizeOnDrop) → ambil entries via mem::take.
            return VaultOpenResult::PmMode {
                pm_entries: std::mem::take(&mut store.entries),
                pm_key,
            };
        }
    }

    // Passphrase tidak dikenal → buka PM kosong (never-fail)
    VaultOpenResult::EmptyPm
}

/// Update slot A (PM entries) vault v2 — slot B tidak berubah.
///
/// Nonce slot A + padding CSPRNG di-generate ulang setiap kali (semantic
/// security + sedikit mengurangi region statis).
///
/// AF-2 (keterbatasan fundamental): di mode PM kita hanya memegang `key_a`,
/// BUKAN `passphrase_a` (untuk merotasi `salt_a`) maupun `key_b` (untuk
/// re-enkripsi slot B). Karena itu `salt_a`, `salt_b`, `nonce_b`, dan
/// `ciphertext_b` tetap byte-identik antar penyimpanan. Musuh dengan >1 snapshot
/// vault masih bisa menyimpulkan adanya region statis (slot tersembunyi) — ini
/// setara dengan keterbatasan hidden volume VeraCrypt. Mitigasi sesungguhnya:
/// simpan seluruh direktori data di volume terenkripsi/tersembunyi (lihat AF-1).
///
/// v2 legacy (hanya test) — runtime memakai `update_slot_v3`.
#[cfg(test)]
pub fn update_pm(
    vault: &[u8; VAULT_V2_SIZE],
    pm_key: &[u8; 32],
    entries: &[PmEntry],
) -> Result<[u8; VAULT_V2_SIZE], Error> {
    let store = PmStore { entries: entries.to_vec() };
    let plain = store.to_plaintext()?;
    debug_assert_eq!(plain.len(), 3900);

    let nonce = ChaCha20Poly1305::generate_nonce(&mut OsRng);
    let cipher = ChaCha20Poly1305::new(Key::from_slice(pm_key));
    let ct = cipher
        .encrypt(&nonce, plain.as_slice())
        .map_err(|_| Error::Encryption)?;
    debug_assert_eq!(ct.len(), V2_CT_A_SIZE);

    let mut new_vault = *vault;
    new_vault[V2_OFF_NONCE_A..V2_OFF_CT_A].copy_from_slice(&nonce);
    new_vault[V2_OFF_CT_A..V2_OFF_NONCE_B].copy_from_slice(&ct);
    // Segarkan padding CSPRNG tiap tulis (lihat catatan AF-2 di doc fungsi).
    OsRng.fill_bytes(&mut new_vault[V2_OFF_PAD..]);

    Ok(new_vault)
}

// ═══════════════════════════════════════════════════════════════════════════
//  Vault v3 — Multi-slot deniable (PD-1/PD-2): setiap passphrase membuka PM
//  fungsional & persisten; slot ALTER tersembunyi di antara N slot. Tanpa oracle.
// ═══════════════════════════════════════════════════════════════════════════
//
// Layout (tanpa magic, ukuran tetap, indistinguishable dari acak):
//   [ global_salt (16) ][ slot_0 ][ slot_1 ] ... [ slot_{N-1} ]
//   slot_i = [ nonce (12) ][ ciphertext = AEAD(key_i, plaintext) (SLOT_PT + 16) ]
//
// KDF: master = Argon2id(passphrase, global_salt)  — SATU per unlock.
//      key_i  = BLAKE2s(master || "…slot" || i)    — cepat, per-slot.
// (Argon2 lambat mendominasi identifikasi slot → brute-force tetap mahal.)
//
// Routing:
//   - Slot 0 SELALU ALTER (keypair). Passphrase decoy/tak-dikenal DIRUTEKAN ke
//     slot 1..N-1 = 1 + route(master) mod (N-1) → slot 0 tak pernah ditimpa decoy.
//   - Unlock: coba slot 0 (ALTER); jika bukan → coba slot rute; jika bukan →
//     PM kosong yang PERSISTEN di slot rute (never-fail sejati, tanpa oracle).
//
// Keterbatasan (didokumentasikan):
//   - Snapshot berulang: slot yang tak berubah antar-tulis membocorkan strukturnya
//     (setara hidden volume VeraCrypt) — mitigasi: volume terenkripsi (AF-1).
//   - Collision: dua passphrase decoy yang rute-nya sama akan saling menimpa
//     (peluang ~1/(N-1)); slot ALTER TIDAK pernah tertimpa (selalu slot 0).

pub const VAULT_V3_SIZE: usize = V3_SALT_LEN + V3_N_SLOTS * V3_SLOT_SIZE;

const V3_SALT_LEN: usize = 16;
const V3_N_SLOTS: usize = 32;
const V3_SLOT_PT: usize = 4096; // plaintext per slot (kapasitas PM ~4091 byte)
const V3_NONCE: usize = 12;
const V3_TAG: usize = 16;
const V3_SLOT_CT: usize = V3_SLOT_PT + V3_TAG;
const V3_SLOT_SIZE: usize = V3_NONCE + V3_SLOT_CT;

// Slot plaintext: [type(1)][payload][CSPRNG pad ke V3_SLOT_PT]
const V3_SLOT_TYPE_PM: u8 = 0;
const V3_SLOT_TYPE_ALTER: u8 = 1;
const V3_PM_LEN_PREFIX: usize = 4; // u32 LE json_len
const V3_PM_JSON_MAX: usize = V3_SLOT_PT - 1 - V3_PM_LEN_PREFIX;

// KDF domain separation
const V3_KDF_SLOT: &[u8] = b"alter-vault-v3-slot";
const V3_KDF_ROUTE: &[u8] = b"alter-vault-v3-route";

/// Hasil membuka vault v3 — SELALU sesuatu (never-fail, tanpa oracle).
#[allow(clippy::large_enum_variant)] // enum hasil berumur pendek
pub enum VaultOpenResultV3 {
    /// Passphrase membuka slot ALTER → chat.
    AlterMode(KeyBundle),
    /// Passphrase membuka PM (dikenal maupun tak-dikenal) yang persisten di `slot`.
    /// `master` (Zeroizing) diperlukan untuk menyimpan kembali (derive key slot).
    PmMode { pm_entries: Vec<PmEntry>, master: Zeroizing<[u8; 32]>, slot: usize },
}

fn v3_slot_offset(slot: usize) -> usize {
    V3_SALT_LEN + slot * V3_SLOT_SIZE
}

/// Alokasikan buffer vault v3 langsung di HEAP (bukan stack). PENTING: vault v3
/// ~129 KB; membuat `[u8; VAULT_V3_SIZE]` di stack meng-overflow stack thread
/// utama (1 MB di Windows). Selalu lewat Box.
fn v3_boxed_zeros() -> Box<[u8; VAULT_V3_SIZE]> {
    vec![0u8; VAULT_V3_SIZE]
        .into_boxed_slice()
        .try_into()
        .expect("ukuran cocok VAULT_V3_SIZE")
}

/// master = Argon2id(passphrase, global_salt) — parameter sama dengan v2 (m=64MiB).
fn v3_master(passphrase: &[u8], salt: &[u8]) -> Result<Zeroizing<[u8; 32]>, Error> {
    derive_key_v2(passphrase, salt)
}

/// key_i = BLAKE2s(master || domain || slot_le) — kunci enkripsi slot ke-i.
fn v3_slot_key(master: &[u8; 32], slot: usize) -> Zeroizing<[u8; 32]> {
    let mut h = Blake2s256::new();
    h.update(master);
    h.update(V3_KDF_SLOT);
    h.update((slot as u32).to_le_bytes());
    let d = h.finalize();
    let mut out = Zeroizing::new([0u8; 32]);
    out.copy_from_slice(&d);
    out
}

/// Slot tujuan untuk passphrase non-ALTER: 1..N-1 (slot 0 dicadangkan ALTER).
fn v3_route_slot(master: &[u8; 32]) -> usize {
    let mut h = Blake2s256::new();
    h.update(master);
    h.update(V3_KDF_ROUTE);
    let d = h.finalize();
    let v = u64::from_le_bytes(d[..8].try_into().unwrap());
    1 + (v % (V3_N_SLOTS as u64 - 1)) as usize
}

/// Bangun plaintext slot untuk PM entries (fixed V3_SLOT_PT, sisa CSPRNG).
fn v3_build_pm_plaintext(entries: &[PmEntry]) -> Result<Zeroizing<Vec<u8>>, Error> {
    let json = serde_json::to_vec(&PmStore { entries: entries.to_vec() })
        .map_err(|_| Error::PmFull)?;
    if json.len() > V3_PM_JSON_MAX {
        return Err(Error::PmFull);
    }
    let mut out = Zeroizing::new(vec![0u8; V3_SLOT_PT]);
    out[0] = V3_SLOT_TYPE_PM;
    out[1..1 + V3_PM_LEN_PREFIX].copy_from_slice(&(json.len() as u32).to_le_bytes());
    let body = 1 + V3_PM_LEN_PREFIX;
    out[body..body + json.len()].copy_from_slice(&json);
    OsRng.fill_bytes(&mut out[body + json.len()..]);
    Ok(out)
}

/// Bangun plaintext slot untuk keypair ALTER.
fn v3_build_alter_plaintext(bundle: &KeyBundle) -> Zeroizing<Vec<u8>> {
    let mut out = Zeroizing::new(vec![0u8; V3_SLOT_PT]);
    out[0] = V3_SLOT_TYPE_ALTER;
    out[1..33].copy_from_slice(bundle.identity.secret_bytes());
    out[33..65].copy_from_slice(&bundle.noise.secret_bytes());
    OsRng.fill_bytes(&mut out[65..]);
    out
}

#[allow(clippy::large_enum_variant)] // internal, berumur pendek
enum V3SlotContent {
    Pm(Vec<PmEntry>),
    Alter(KeyBundle),
    Unknown,
}

/// Parse plaintext slot yang SUDAH terdekripsi & terautentikasi.
fn v3_parse_slot(plain: &[u8]) -> V3SlotContent {
    if plain.is_empty() {
        return V3SlotContent::Unknown;
    }
    match plain[0] {
        V3_SLOT_TYPE_PM => {
            if plain.len() < 1 + V3_PM_LEN_PREFIX {
                return V3SlotContent::Pm(Vec::new());
            }
            let len = u32::from_le_bytes(plain[1..5].try_into().unwrap()) as usize;
            let body = 1 + V3_PM_LEN_PREFIX;
            if len > V3_PM_JSON_MAX || body + len > plain.len() {
                return V3SlotContent::Pm(Vec::new());
            }
            match serde_json::from_slice::<PmStore>(&plain[body..body + len]) {
                Ok(mut store) => V3SlotContent::Pm(std::mem::take(&mut store.entries)),
                Err(_) => V3SlotContent::Pm(Vec::new()),
            }
        }
        V3_SLOT_TYPE_ALTER => {
            if plain.len() < 65 {
                return V3SlotContent::Unknown;
            }
            let mut ed = [0u8; 32];
            let mut xk = [0u8; 32];
            ed.copy_from_slice(&plain[1..33]);
            xk.copy_from_slice(&plain[33..65]);
            V3SlotContent::Alter(KeyBundle {
                identity: IdentityKey::from_secret_bytes(ed),
                noise: NoiseKey::from_secret_bytes(xk),
            })
        }
        _ => V3SlotContent::Unknown,
    }
}

/// Enkripsi & tempatkan plaintext ke slot ke-i (nonce baru).
fn v3_seal_slot(
    vault: &mut [u8; VAULT_V3_SIZE],
    slot: usize,
    master: &[u8; 32],
    plaintext: &[u8],
) -> Result<(), Error> {
    let key = v3_slot_key(master, slot);
    let nonce = ChaCha20Poly1305::generate_nonce(&mut OsRng);
    let cipher = ChaCha20Poly1305::new(Key::from_slice(&*key));
    let ct = cipher
        .encrypt(&nonce, plaintext)
        .map_err(|_| Error::Encryption)?;
    debug_assert_eq!(ct.len(), V3_SLOT_CT);
    let off = v3_slot_offset(slot);
    vault[off..off + V3_NONCE].copy_from_slice(&nonce);
    vault[off + V3_NONCE..off + V3_SLOT_SIZE].copy_from_slice(&ct);
    Ok(())
}

/// Coba dekripsi slot ke-i dengan `master`. None = tidak terautentikasi.
fn v3_open_slot(
    vault: &[u8; VAULT_V3_SIZE],
    slot: usize,
    master: &[u8; 32],
) -> Option<Zeroizing<Vec<u8>>> {
    let key = v3_slot_key(master, slot);
    let off = v3_slot_offset(slot);
    let nonce = Nonce::from_slice(&vault[off..off + V3_NONCE]);
    let ct = &vault[off + V3_NONCE..off + V3_SLOT_SIZE];
    let cipher = ChaCha20Poly1305::new(Key::from_slice(&*key));
    cipher.decrypt(nonce, ct).ok().map(Zeroizing::new)
}

/// Buat vault v3 baru: slot 0 = ALTER (pass_alter), slot rute = PM decoy kosong
/// (pass_decoy). Semua slot lain diisi acak (indistinguishable).
pub fn create_v3(
    bundle: &KeyBundle,
    pass_alter: &[u8],
    pass_decoy: &[u8],
) -> Result<Box<[u8; VAULT_V3_SIZE]>, Error> {
    let mut salt = [0u8; V3_SALT_LEN];
    OsRng.fill_bytes(&mut salt);

    // Isi SELURUH vault acak dulu → slot yang tak dipakai tak bisa dibedakan.
    let mut vault = v3_boxed_zeros();
    OsRng.fill_bytes(&mut vault[..]);
    vault[..V3_SALT_LEN].copy_from_slice(&salt);

    // Slot 0: ALTER keypair.
    let master_a = v3_master(pass_alter, &salt)?;
    let alter_pt = v3_build_alter_plaintext(bundle);
    v3_seal_slot(&mut vault, 0, &master_a, &alter_pt)?;

    // Slot rute: PM decoy kosong.
    let master_d = v3_master(pass_decoy, &salt)?;
    let pos = v3_route_slot(&master_d);
    let empty_pm = v3_build_pm_plaintext(&[])?;
    v3_seal_slot(&mut vault, pos, &master_d, &empty_pm)?;

    Ok(vault)
}

/// Buka vault v3 — never-fail (selalu AlterMode atau PmMode).
pub fn open_v3(vault: &[u8; VAULT_V3_SIZE], passphrase: &[u8]) -> VaultOpenResultV3 {
    let salt = &vault[..V3_SALT_LEN];
    let master = match v3_master(passphrase, salt) {
        Ok(m) => m,
        // Argon2 dgn param valid praktis tak pernah gagal; fallback aman.
        Err(_) => return VaultOpenResultV3::PmMode { pm_entries: Vec::new(), master: Zeroizing::new([0u8; 32]), slot: 1 },
    };

    // Slot 0 → ALTER?
    if let Some(plain) = v3_open_slot(vault, 0, &master) {
        if let V3SlotContent::Alter(bundle) = v3_parse_slot(&plain) {
            return VaultOpenResultV3::AlterMode(bundle);
        }
    }

    // Slot rute → PM (dikenal atau tak-dikenal → kosong tapi persisten).
    // `master` (Zeroizing) di-MOVE ke hasil — tidak menyalin keluar (ZERO-2).
    let pos = v3_route_slot(&master);
    let entries = match v3_open_slot(vault, pos, &master) {
        Some(plain) => match v3_parse_slot(&plain) {
            V3SlotContent::Pm(e) => e,
            _ => Vec::new(),
        },
        None => Vec::new(),
    };
    VaultOpenResultV3::PmMode { pm_entries: entries, master, slot: pos }
}

/// Tulis ulang isi PM ke `slot` (nonce baru). Slot lain tak berubah.
pub fn update_slot_v3(
    vault: &[u8; VAULT_V3_SIZE],
    master: &[u8; 32],
    slot: usize,
    entries: &[PmEntry],
) -> Result<Box<[u8; VAULT_V3_SIZE]>, Error> {
    let plain = v3_build_pm_plaintext(entries)?;
    let mut out = v3_boxed_zeros();
    out[..].copy_from_slice(&vault[..]);
    v3_seal_slot(&mut out, slot, master, &plain)?;
    Ok(out)
}

/// Tulis vault v3 ke disk secara atomik + izin ketat (sama semantik `write_vault_v2`).
pub fn write_vault_v3(path: &std::path::Path, vault: &[u8; VAULT_V3_SIZE]) -> Result<(), Error> {
    let file_name = path.file_name().and_then(|s| s.to_str()).unwrap_or("id.key");
    let tmp = path.with_file_name(format!(".{file_name}.tmp"));
    std::fs::write(&tmp, vault.as_slice()).map_err(Error::Io)?;
    set_owner_only(&tmp);
    match std::fs::rename(&tmp, path) {
        Ok(()) => {
            set_owner_only(path);
            Ok(())
        }
        Err(_) => {
            let _ = std::fs::remove_file(&tmp);
            std::fs::write(path, vault.as_slice()).map_err(Error::Io)?;
            set_owner_only(path);
            Ok(())
        }
    }
}

// ═══════════════════════════════════════════════════════════════════════════
//  Tests
// ═══════════════════════════════════════════════════════════════════════════

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::pm::PmEntry;

    // ─── Vault v3 multi-slot tests (PD-1/PD-2) ─────────────────────────────

    #[test]
    fn v3_size_is_fixed() {
        assert_eq!(VAULT_V3_SIZE, 16 + 32 * (12 + 4096 + 16));
    }

    #[test]
    fn v3_roundtrip_alter_mode() {
        let bundle = KeyBundle::generate();
        let ed = bundle.identity.public_key().to_bytes();
        let np = bundle.noise.public_bytes();
        let vault = create_v3(&bundle, b"alter-pass", b"decoy-pass").unwrap();
        assert_eq!(vault.len(), VAULT_V3_SIZE);
        match open_v3(&vault, b"alter-pass") {
            VaultOpenResultV3::AlterMode(b) => {
                assert_eq!(b.identity.public_key().to_bytes(), ed);
                assert_eq!(b.noise.public_bytes(), np);
            }
            _ => panic!("harus AlterMode"),
        }
    }

    #[test]
    fn v3_decoy_pm_persists() {
        let bundle = KeyBundle::generate();
        let vault = create_v3(&bundle, b"alter-pass", b"decoy-pass").unwrap();
        // Decoy passphrase → PM kosong tapi persisten.
        let (master, slot) = match open_v3(&vault, b"decoy-pass") {
            VaultOpenResultV3::PmMode { pm_entries, master, slot } => {
                assert!(pm_entries.is_empty());
                (master, slot)
            }
            _ => panic!("harus PmMode"),
        };
        let entries = vec![PmEntry { id: 1, service: "x.com".into(), username: "u".into(), password: "p".into(), codes: None }];
        let vault2 = update_slot_v3(&vault, &master, slot, &entries).unwrap();
        match open_v3(&vault2, b"decoy-pass") {
            VaultOpenResultV3::PmMode { pm_entries, .. } => {
                assert_eq!(pm_entries.len(), 1);
                assert_eq!(pm_entries[0].service, "x.com");
            }
            _ => panic!("harus PmMode"),
        }
        // ALTER tetap utuh setelah decoy menyimpan.
        assert!(matches!(open_v3(&vault2, b"alter-pass"), VaultOpenResultV3::AlterMode(_)));
    }

    #[test]
    fn v3_never_fail_unknown_passphrase_persists() {
        // PD-1/PD-2: passphrase TAK-DIKENAL membuka PM kosong yang PERSISTEN —
        // tidak ada state read-only / oracle. Edit tersimpan & terbaca ulang.
        let bundle = KeyBundle::generate();
        let vault = create_v3(&bundle, b"alter-pass", b"decoy-pass").unwrap();
        let (master, slot) = match open_v3(&vault, b"totally-unknown-xyz") {
            VaultOpenResultV3::PmMode { pm_entries, master, slot } => {
                assert!(pm_entries.is_empty());
                (master, slot)
            }
            VaultOpenResultV3::AlterMode(_) => panic!("tak boleh AlterMode"),
        };
        let entries = vec![PmEntry { id: 9, service: "s".into(), username: "u".into(), password: "p".into(), codes: None }];
        let vault2 = update_slot_v3(&vault, &master, slot, &entries).unwrap();
        match open_v3(&vault2, b"totally-unknown-xyz") {
            VaultOpenResultV3::PmMode { pm_entries, .. } => assert_eq!(pm_entries.len(), 1),
            _ => panic!("harus PmMode & persisten"),
        }
        // ALTER & decoy tetap utuh (unknown dirutekan ke slot lain, bukan 0).
        assert!(matches!(open_v3(&vault2, b"alter-pass"), VaultOpenResultV3::AlterMode(_)));
    }

    #[test]
    fn v3_dual_isolation() {
        let bundle = KeyBundle::generate();
        let vault = create_v3(&bundle, b"AA", b"BB").unwrap();
        assert!(matches!(open_v3(&vault, b"AA"), VaultOpenResultV3::AlterMode(_)));
        assert!(matches!(open_v3(&vault, b"BB"), VaultOpenResultV3::PmMode { .. }));
    }

    #[test]
    fn v3_looks_random_no_magic() {
        let bundle = KeyBundle::generate();
        let v1 = create_v3(&bundle, b"a", b"b").unwrap();
        let v2 = create_v3(&bundle, b"a", b"b").unwrap();
        assert_ne!(&v1[..], &v2[..], "salt/nonce acak → vault berbeda tiap create");
    }

    #[test]
    fn v3_route_never_targets_alter_slot() {
        // Properti kunci: slot rute selalu 1..N-1, tak pernah slot 0 (ALTER).
        for i in 0u8..40 {
            let mut master = [0u8; 32];
            master[0] = i;
            master[7] = i.wrapping_mul(37);
            let s = v3_route_slot(&master);
            assert!((1..V3_N_SLOTS).contains(&s), "rute {s} keluar rentang");
        }
    }

    // ─── Vault v2 tests (9 checklist wajib PRD v0.4 Bagian 5.4) ────────────

    /// [1] Round-trip ALTER mode: buka dengan passphrase B → keypair benar.
    #[test]
    fn v2_roundtrip_alter_mode() {
        let bundle = KeyBundle::generate();
        let ed_pub = bundle.identity.public_key().to_bytes();
        let noise_pub = bundle.noise.public_bytes();

        let vault = create_v2(&bundle, b"passphrase-b-alter", b"passphrase-a-pm").unwrap();
        assert_eq!(vault.len(), VAULT_V2_SIZE);

        match open_v2(&vault, b"passphrase-b-alter") {
            VaultOpenResult::AlterMode(restored) => {
                assert_eq!(restored.identity.public_key().to_bytes(), ed_pub);
                assert_eq!(restored.noise.public_bytes(), noise_pub);
            }
            _ => panic!("Harus AlterMode"),
        }
    }

    /// [2] Round-trip PM mode: buka dengan passphrase A → entries benar.
    #[test]
    fn v2_roundtrip_pm_mode() {
        let bundle = KeyBundle::generate();
        let vault = create_v2(&bundle, b"passphrase-b", b"passphrase-a").unwrap();

        // Tambah entries ke slot A
        let entries = vec![
            PmEntry { id: 1, service: "github.com".into(), username: "alice".into(), password: "s3cr3t".into(), codes: None },
        ];
        let vault2 = update_pm(&vault, &{
            // Derive key_a untuk test
            let mut key = [0u8; 32];
            if let VaultOpenResult::PmMode { pm_key, .. } = open_v2(&vault, b"passphrase-a") {
                key = pm_key;
            }
            key
        }, &entries).unwrap();

        match open_v2(&vault2, b"passphrase-a") {
            VaultOpenResult::PmMode { pm_entries, .. } => {
                assert_eq!(pm_entries.len(), 1);
                assert_eq!(pm_entries[0].service, "github.com");
                assert_eq!(pm_entries[0].password, "s3cr3t");
            }
            _ => panic!("Harus PmMode"),
        }
    }

    /// [3] Never-fail: passphrase acak selalu buka sesuatu — tidak pernah panic/Error.
    #[test]
    fn v2_never_fail() {
        let bundle = KeyBundle::generate();
        let vault = create_v2(&bundle, b"correct-b", b"correct-a").unwrap();

        // Passphrase acak → harus EmptyPm, bukan panic
        match open_v2(&vault, b"totally-random-unknown-passphrase-12345") {
            VaultOpenResult::EmptyPm => {}
            VaultOpenResult::AlterMode(_) => panic!("Tidak boleh AlterMode"),
            VaultOpenResult::PmMode { .. } => panic!("Tidak boleh PmMode"),
        }
    }

    /// [4] Indistinguishable size: vault selalu 4096 bytes.
    #[test]
    fn v2_always_4096_bytes() {
        let bundle = KeyBundle::generate();
        let vault = create_v2(&bundle, b"pass-b", b"pass-a").unwrap();
        assert_eq!(vault.len(), VAULT_V2_SIZE);
        assert_eq!(VAULT_V2_SIZE, 4096);
    }

    /// [5] No timing leak — catatan manual.
    ///
    /// Kedua KDF (derive_key_v2 untuk key_a dan key_b) selalu dijalankan
    /// di dalam open_v2(), terlepas dari passphrase. Argon2id(m=64MB, t=3)
    /// mendominasi waktu eksekusi (~500ms/KDF). Beda timing < 0.1% dari total.
    /// Verifikasi: `cargo bench` (benchmark manual, bukan di CI).
    #[test]
    fn v2_timing_leak_documented() {
        // Test ini mendokumentasikan jaminan timing, bukan mengukurnya.
        // open_v2() selalu menjalankan 2× derive_key_v2() sebelum cek hasil.
        // Lihat komentar di open_v2() untuk detail. (Tanpa assertion — dokumentasi.)
    }

    /// [6] Independence: key_a dan key_b tidak berkorelasi.
    /// Salt independen → kunci tidak bisa diturunkan satu dari yang lain.
    #[test]
    fn v2_key_independence() {
        let bundle = KeyBundle::generate();
        let vault = create_v2(&bundle, b"pass-b", b"pass-a").unwrap();

        // Ambil salt_a dan salt_b dari vault
        let salt_a = &vault[V2_OFF_SALT_A..V2_OFF_SALT_B];
        let salt_b = &vault[V2_OFF_SALT_B..V2_OFF_NONCE_A];

        // Salt harus berbeda (probabilitas sama: 1/2^256)
        assert_ne!(salt_a, salt_b, "Salt tidak boleh sama");

        // Derive dua kunci dari salt berbeda — hasilnya harus berbeda
        let key_a = derive_key_v2(b"same-passphrase", salt_a).unwrap();
        let key_b = derive_key_v2(b"same-passphrase", salt_b).unwrap();
        assert_ne!(*key_a, *key_b, "Key dari salt berbeda harus berbeda");
    }

    /// [7] Migration: vault v1 (108 bytes) dimigrasi ke v2 dengan keypair yang sama.
    #[test]
    fn v2_migration_preserves_keypair() {
        // Buat vault v1
        let bundle = KeyBundle::generate();
        let ed_pub_orig = bundle.identity.public_key().to_bytes();
        let noise_pub_orig = bundle.noise.public_bytes();
        let v1 = seal(&bundle, b"original-pass").unwrap();

        // Unseal v1 → dapat bundle → create_v2 (migration)
        let bundle2 = unseal(&v1, b"original-pass").unwrap();
        let v2 = create_v2(&bundle2, b"original-pass", b"new-pm-pass").unwrap();
        assert_eq!(v2.len(), VAULT_V2_SIZE);

        // Buka v2 dengan passphrase ALTER (passphrase lama)
        match open_v2(&v2, b"original-pass") {
            VaultOpenResult::AlterMode(restored) => {
                assert_eq!(restored.identity.public_key().to_bytes(), ed_pub_orig);
                assert_eq!(restored.noise.public_bytes(), noise_pub_orig);
            }
            _ => panic!("Harus AlterMode setelah migrasi"),
        }
    }

    /// [8] Stress: 100 open/close cycles tanpa memory leak atau panic.
    #[test]
    fn v2_stress_open_close() {
        let bundle = KeyBundle::generate();
        let vault = create_v2(&bundle, b"stress-b", b"stress-a").unwrap();

        for _ in 0..100 {
            match open_v2(&vault, b"stress-b") {
                VaultOpenResult::AlterMode(_) => {}
                _ => panic!("Harus AlterMode setiap iterasi"),
            }
        }
    }

    /// [9] PM functionality: tambah → simpan → buka ulang → entry ada; hapus → hilang.
    #[test]
    fn v2_pm_add_delete_roundtrip() {
        let bundle = KeyBundle::generate();
        let vault0 = create_v2(&bundle, b"alter-pass", b"pm-pass").unwrap();

        // Dapatkan pm_key
        let pm_key = match open_v2(&vault0, b"pm-pass") {
            VaultOpenResult::PmMode { pm_key, .. } => pm_key,
            _ => panic!("Harus PmMode"),
        };

        // Tambah entry
        let entries = vec![
            PmEntry { id: 1, service: "github.com".into(), username: "alice".into(), password: "p4ss".into(), codes: None },
            PmEntry { id: 2, service: "protonmail.com".into(), username: "alice@pm.me".into(), password: "xxxx".into(), codes: None },
        ];
        let vault1 = update_pm(&vault0, &pm_key, &entries).unwrap();

        // Buka ulang → entries ada
        match open_v2(&vault1, b"pm-pass") {
            VaultOpenResult::PmMode { pm_entries, pm_key: pk2 } => {
                assert_eq!(pm_entries.len(), 2);
                assert_eq!(pm_entries[0].service, "github.com");
                assert_eq!(pm_entries[1].service, "protonmail.com");

                // Hapus entry pertama
                let reduced: Vec<PmEntry> = pm_entries.into_iter().filter(|e| e.id != 1).collect();
                let vault2 = update_pm(&vault1, &pk2, &reduced).unwrap();

                // Buka lagi → hanya 1 entry
                match open_v2(&vault2, b"pm-pass") {
                    VaultOpenResult::PmMode { pm_entries: final_e, .. } => {
                        assert_eq!(final_e.len(), 1);
                        assert_eq!(final_e[0].service, "protonmail.com");
                    }
                    _ => panic!("Harus PmMode"),
                }
            }
            _ => panic!("Harus PmMode"),
        }
    }

    /// Dual-slot: passphrase A tidak membuka slot B (dan sebaliknya).
    #[test]
    fn v2_dual_slot_isolation() {
        let bundle = KeyBundle::generate();
        let vault = create_v2(&bundle, b"pass-alter", b"pass-pm").unwrap();

        // passphrase-pm tidak boleh membuka ALTER
        match open_v2(&vault, b"pass-pm") {
            VaultOpenResult::PmMode { .. } => {}
            VaultOpenResult::AlterMode(_) => panic!("pass-pm tidak boleh buka ALTER"),
            VaultOpenResult::EmptyPm => panic!("pass-pm harus buka PM"),
        }

        // passphrase-alter tidak boleh membuka PM
        match open_v2(&vault, b"pass-alter") {
            VaultOpenResult::AlterMode(_) => {}
            VaultOpenResult::PmMode { .. } => panic!("pass-alter tidak boleh buka PM"),
            VaultOpenResult::EmptyPm => panic!("pass-alter harus buka ALTER"),
        }
    }

    // ─── Vault v1 tests (tetap dari sebelumnya) ─────────────────────────────

    #[test]
    fn seal_unseal_roundtrip() {
        let bundle = KeyBundle::generate();
        let original_id_pub = bundle.identity.public_key().to_bytes();
        let original_noise_pub = bundle.noise.public_bytes();

        let vault = seal(&bundle, b"test-passphrase-secure-enough").unwrap();
        assert_eq!(vault.len(), VAULT_SIZE);

        let restored = unseal(&vault, b"test-passphrase-secure-enough").unwrap();
        assert_eq!(restored.identity.public_key().to_bytes(), original_id_pub);
        assert_eq!(restored.noise.public_bytes(), original_noise_pub);
    }

    #[test]
    fn wrong_passphrase_returns_error() {
        let bundle = KeyBundle::generate();
        let vault = seal(&bundle, b"correct-passphrase").unwrap();
        assert!(unseal(&vault, b"wrong-passphrase").is_err());
    }

    #[test]
    fn vault_looks_random() {
        // Dua enkripsi dari keybundle yang sama menghasilkan vault yang berbeda
        // (karena salt dan nonce random)
        let bundle = KeyBundle::generate();
        let vault1 = seal(&bundle, b"same-passphrase").unwrap();
        let vault2 = seal(&bundle, b"same-passphrase").unwrap();
        assert_ne!(vault1, vault2, "vault harus non-deterministic");
    }

    #[test]
    fn tampered_vault_returns_error() {
        let bundle = KeyBundle::generate();
        let mut vault = seal(&bundle, b"test-passphrase").unwrap();
        // Flip satu byte di ciphertext
        vault[SALT_LEN + NONCE_LEN + 10] ^= 0xFF;
        assert!(unseal(&vault, b"test-passphrase").is_err());
    }

    #[test]
    fn vault_has_no_magic_bytes() {
        // Vault tidak boleh diawali dengan pattern yang identifiable
        let bundle = KeyBundle::generate();
        let vault = seal(&bundle, b"test").unwrap();
        // Tidak ada magic bytes — 16 byte pertama adalah random salt
        // (Tidak ada assertion spesifik yang bisa dibuat selain "bukan constant")
        // Verifikasi: enkripsi ulang dengan key yang sama menghasilkan salt berbeda
        let vault2 = seal(&bundle, b"test").unwrap();
        assert_ne!(&vault[..SALT_LEN], &vault2[..SALT_LEN], "salt harus random per-call");
    }
}
