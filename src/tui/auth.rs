//! Authentication handlers: unlock, create, migrate.

use crossterm::event::{KeyCode, KeyEvent};
use zeroize::Zeroize;

use crate::contacts;
use crate::identity::vault;
use crate::identity::keypair::KeyBundle;

use super::app::{App, build_self_keys, refresh_invite};
use super::contact::{inject_all_client_auth_keys, load_contacts_into, trigger_service_launch};
use super::types::{CreateComputed, CreatePhase, Screen, UnlockComputed};

pub(super) fn handle_unlock_key(app: &mut App, key: KeyEvent) -> bool {
    use tokio::sync::mpsc;
    match key.code {
        KeyCode::Esc => return true,
        KeyCode::Enter => {
            match vault::read_vault_raw(&app.vault_path) {
                Err(_) => {
                    app.auth_error = Some("Vault tidak terbaca.".into());
                }
                Ok(bytes) => {
                    // Salin passphrase ke Vec agar bisa dipindah ke spawn_blocking
                    let passphrase = zeroize::Zeroizing::new(app.pass_input.as_bytes().to_vec());
                    let (tx, rx) = mpsc::unbounded_channel::<UnlockComputed>();
                    app.unlock_rx = Some(rx);
                    app.auth_error = None;
                    app.screen = Screen::Unlocking;
                    tokio::task::spawn_blocking(move || {
                        let computed = compute_unlock(bytes, &passphrase);
                        let _ = tx.send(computed);
                    });
                }
            }
        }
        KeyCode::Backspace => { app.pass_input.pop(); }
        KeyCode::Char(c) => app.pass_input.push(c),
        _ => {}
    }
    false
}

/// Komputasi berat (KDF + dekripsi) — dipanggil dari spawn_blocking, tidak menyentuh App.
pub(super) fn compute_unlock(bytes: Vec<u8>, passphrase: &[u8]) -> UnlockComputed {
    match vault::detect_version(&bytes) {
        vault::VaultVersion::V1 => {
            let v1: [u8; vault::VAULT_SIZE] = match bytes.try_into() {
                Ok(v) => v,
                Err(_) => return UnlockComputed::Err("Vault tidak valid.".into()),
            };
            match vault::unseal(&v1, passphrase) {
                Ok(bundle) => UnlockComputed::NeedsMigration(bundle),
                Err(_) => UnlockComputed::Err("Passphrase salah atau vault rusak.".into()),
            }
        }
        vault::VaultVersion::V2 => {
            // Vault v2 lama: migrasi ke v3 HANYA lewat passphrase ALTER (agar
            // identitas/keypair terjaga). Passphrase decoy/tak-dikenal ditolak
            // sampai migrasi selesai — v2 legacy, migrasi satu kali.
            let v2: [u8; vault::VAULT_V2_SIZE] = match bytes.try_into() {
                Ok(v) => v,
                Err(_) => return UnlockComputed::Err("Vault tidak valid.".into()),
            };
            match vault::open_v2(&v2, passphrase) {
                vault::VaultOpenResult::AlterMode(bundle) => UnlockComputed::NeedsMigration(bundle),
                _ => UnlockComputed::Err(
                    "Vault format lama. Masuk dengan passphrase ALTER untuk migrasi ke format baru.".into(),
                ),
            }
        }
        vault::VaultVersion::V3 => {
            // Box (heap): vault v3 ~129 KB — jangan di stack (overflow thread).
            let v3: Box<[u8; vault::VAULT_V3_SIZE]> = match bytes.into_boxed_slice().try_into() {
                Ok(v) => v,
                Err(_) => return UnlockComputed::Err("Vault tidak valid.".into()),
            };
            match vault::open_v3(&v3, passphrase) {
                vault::VaultOpenResultV3::AlterMode(bundle) => UnlockComputed::AlterMode(bundle),
                vault::VaultOpenResultV3::PmMode { pm_entries, master, slot } => {
                    UnlockComputed::PmMode { pm_entries, master, slot, vault: v3 }
                }
            }
        }
        vault::VaultVersion::Unknown => {
            UnlockComputed::Err("Format vault tidak dikenal.".into())
        }
    }
}

/// Terapkan hasil KDF ke App — berjalan kembali di main thread setelah spawn_blocking selesai.
pub(super) fn apply_unlock_result(app: &mut App, computed: UnlockComputed) {
    app.unlock_rx = None;
    match computed {
        UnlockComputed::AlterMode(bundle) => {
            app.pass_input.zeroize();
            app.contacts_key = Some(contacts::derive_contacts_key(&bundle));
            // L-06: simpan juga key KDF lama untuk fallback baca file kontak pra-migrasi.
            app.contacts_key_legacy = Some(contacts::derive_contacts_key_legacy(&bundle));
            app.keys = Some(build_self_keys(&bundle, None));
            app.lock_secrets(); // MEM-1: mlock setelah secret di lokasi final
            refresh_invite(app);
            app.auth_error = None;
            load_contacts_into(app);
            // SEC-13: inject auth keys + launch onion service dengan kunci kontak.
            // No-op bila bootstrap Tor belum selesai; handler tor_rx memanggil ulang.
            inject_all_client_auth_keys(app);
            trigger_service_launch(app);
            app.init_step = 1;
            app.init_start_tick = app.tick_count;
            app.screen = Screen::Init;
        }
        UnlockComputed::PmMode { pm_entries, master, slot, vault } => {
            app.pass_input.zeroize();
            app.pm_entries = pm_entries;
            app.pm_master = Some(master); // sudah Zeroizing (ZERO-2)
            app.pm_slot = Some(slot);
            app.lock_secrets(); // MEM-1: mlock setelah secret di lokasi final
            app.pm_vault_bytes = Some(vault);
            app.screen = Screen::PmMain;
        }
        UnlockComputed::NeedsMigration(bundle) => {
            // JANGAN zeroize pass_input — akan dipakai sebagai passphrase B saat migrasi
            app.migration_bundle = Some(bundle);
            app.auth_error = None;
            app.migration_phase = 0;
            app.screen = Screen::Migrate;
        }
        UnlockComputed::Err(msg) => {
            app.pass_input.zeroize();
            app.auth_error = Some(msg);
            app.screen = Screen::Unlock;
        }
    }
}

pub(super) fn handle_create_key(app: &mut App, key: KeyEvent) -> bool {
    match key.code {
        KeyCode::Esc => return true,
        KeyCode::Backspace => match app.create_phase {
            CreatePhase::AlterPass    => { app.pass_input.pop(); }
            CreatePhase::AlterConfirm => { app.pass_confirm.pop(); }
            CreatePhase::PmPass       => { app.pm_pass_input.pop(); }
            CreatePhase::PmConfirm    => { app.pm_pass_confirm.pop(); }
        },
        KeyCode::Char(c) => match app.create_phase {
            CreatePhase::AlterPass    => app.pass_input.push(c),
            CreatePhase::AlterConfirm => app.pass_confirm.push(c),
            CreatePhase::PmPass       => app.pm_pass_input.push(c),
            CreatePhase::PmConfirm    => app.pm_pass_confirm.push(c),
        },
        KeyCode::Enter => match app.create_phase {
            CreatePhase::AlterPass => {
                if app.pass_input.is_empty() {
                    app.auth_error = Some("Passphrase ALTER tidak boleh kosong.".into());
                } else {
                    app.auth_error = None;
                    app.create_phase = CreatePhase::AlterConfirm;
                }
            }
            CreatePhase::AlterConfirm => {
                if app.pass_confirm != app.pass_input {
                    app.auth_error = Some("Passphrase ALTER tidak cocok. Ulangi.".into());
                    app.pass_input.zeroize();
                    app.pass_confirm.zeroize();
                    app.create_phase = CreatePhase::AlterPass;
                } else {
                    app.pass_confirm.zeroize();
                    app.auth_error = None;
                    app.create_phase = CreatePhase::PmPass;
                }
            }
            CreatePhase::PmPass => {
                if app.pm_pass_input.is_empty() {
                    app.auth_error = Some("Passphrase PM tidak boleh kosong.".into());
                } else if app.pm_pass_input == app.pass_input {
                    app.auth_error = Some(
                        "Passphrase PM tidak boleh sama dengan passphrase ALTER.".into(),
                    );
                } else {
                    app.auth_error = None;
                    app.create_phase = CreatePhase::PmConfirm;
                }
            }
            CreatePhase::PmConfirm => {
                if app.pm_pass_confirm != app.pm_pass_input {
                    app.auth_error = Some("Passphrase PM tidak cocok. Ulangi.".into());
                    app.pm_pass_input.zeroize();
                    app.pm_pass_confirm.zeroize();
                    app.create_phase = CreatePhase::PmPass;
                } else {
                    // Registrasi vault butuh 2x Argon2id (slot ALTER + slot PM,
                    // m=64MB tiap KDF) — dulu dipanggil langsung di key handler
                    // ini, menahan render loop TANPA spinner sampai KDF selesai
                    // (beda dari jalur unlock yang sudah benar). Sekarang sama
                    // pola dengan unlock: spawn_blocking + Screen::Creating.
                    use tokio::sync::mpsc;
                    let alter_pass = zeroize::Zeroizing::new(app.pass_input.as_bytes().to_vec());
                    let pm_pass = zeroize::Zeroizing::new(app.pm_pass_input.as_bytes().to_vec());
                    let vault_path = app.vault_path.clone();
                    let (tx, rx) = mpsc::unbounded_channel::<CreateComputed>();
                    app.create_rx = Some(rx);
                    app.auth_error = None;
                    app.screen = Screen::Creating;
                    tokio::task::spawn_blocking(move || {
                        let computed = compute_create(vault_path, None, alter_pass, pm_pass);
                        let _ = tx.send(computed);
                    });
                }
            }
        },
        _ => {}
    }
    false
}

pub(super) fn handle_init_key(app: &mut App, key: KeyEvent) -> bool {
    match key.code {
        KeyCode::Esc => return true,
        KeyCode::Enter if app.init_step >= 4 => {
            app.screen = Screen::Main;
        }
        _ => {}
    }
    false
}

/// Komputasi berat (2x Argon2id + tulis file) — dipanggil dari spawn_blocking,
/// tidak menyentuh App (sama kontrak dengan `compute_unlock`).
///
/// `existing_bundle`: `None` untuk registrasi vault baru (bundle digenerate
/// di sini). `Some` untuk migrasi v1/v2->v3 — bundle adalah keypair identitas
/// LAMA yang sudah di-unseal saat unlock; migrasi TIDAK boleh menggenerate
/// identitas baru (itu akan mengubah fingerprint & memutus semua kontak).
fn compute_create(
    vault_path: std::path::PathBuf,
    existing_bundle: Option<KeyBundle>,
    pass_alter: zeroize::Zeroizing<Vec<u8>>,
    pass_decoy: zeroize::Zeroizing<Vec<u8>>,
) -> CreateComputed {
    let bundle = existing_bundle.unwrap_or_else(KeyBundle::generate);
    let v3 = match vault::create_v3(&bundle, &pass_alter, &pass_decoy) {
        Ok(v) => v,
        Err(_) => return CreateComputed::Err("Gagal membuat vault.".into()),
    };
    match vault::write_vault_v3(&vault_path, &v3) {
        Ok(()) => CreateComputed::Ok(Box::new(bundle)),
        Err(_) => CreateComputed::Err("Gagal membuat vault.".into()),
    }
}

/// Terapkan hasil registrasi vault ke App — berjalan kembali di main thread
/// setelah spawn_blocking selesai (sama kontrak dengan `apply_unlock_result`).
pub(super) fn apply_create_result(app: &mut App, computed: CreateComputed) {
    app.create_rx = None;
    match computed {
        CreateComputed::Ok(bundle) => {
            app.pass_input.zeroize();
            app.pass_confirm.zeroize();
            app.pm_pass_input.zeroize();
            app.pm_pass_confirm.zeroize();
            app.contacts_key = Some(contacts::derive_contacts_key(&bundle));
            // L-06: simpan juga key KDF lama untuk fallback baca file kontak pra-migrasi.
            app.contacts_key_legacy = Some(contacts::derive_contacts_key_legacy(&bundle));
            app.keys = Some(build_self_keys(&bundle, None));
            app.lock_secrets(); // MEM-1: mlock setelah secret di lokasi final
            refresh_invite(app);
            load_contacts_into(app);
            app.auth_error = None;
            app.create_phase = CreatePhase::AlterPass;
            app.init_step = 1;
            app.init_start_tick = app.tick_count;
            app.screen = Screen::Init;
            app.show_onboard_after_init = true;
        }
        CreateComputed::Err(msg) => {
            // Field TIDAK di-zeroize — biarkan user retry tanpa mengulang
            // ketik ulang 4 passphrase (sama semantik dengan kode lama).
            app.auth_error = Some(msg);
            app.screen = Screen::Create;
        }
    }
}

pub(super) fn handle_migrate_key(app: &mut App, key: KeyEvent) -> bool {
    match key.code {
        KeyCode::Esc => return true,
        KeyCode::Backspace => {
            if app.migration_phase == 0 {
                app.pm_pass_input.pop();
            } else {
                app.pm_pass_confirm.pop();
            }
        }
        KeyCode::Char(c) => {
            if app.migration_phase == 0 {
                app.pm_pass_input.push(c);
            } else {
                app.pm_pass_confirm.push(c);
            }
        }
        KeyCode::Enter => {
            if app.migration_phase == 0 {
                if app.pm_pass_input.is_empty() {
                    app.auth_error = Some("Passphrase PM tidak boleh kosong.".into());
                } else if app.pm_pass_input == app.pass_input {
                    app.auth_error = Some(
                        "Passphrase PM tidak boleh sama dengan passphrase ALTER.".into(),
                    );
                } else {
                    app.auth_error = None;
                    app.migration_phase = 1;
                }
            } else {
                if app.pm_pass_confirm != app.pm_pass_input {
                    app.auth_error = Some("Passphrase tidak cocok. Ulangi.".into());
                    app.pm_pass_input.zeroize();
                    app.pm_pass_confirm.zeroize();
                    app.migration_phase = 0;
                } else {
                    let Some(bundle) = app.migration_bundle.take() else {
                        app.auth_error = Some("State error: bundle tidak ada.".into());
                        return false;
                    };
                    // Sama alasan dengan registrasi baru: 2x Argon2id (m=64MB)
                    // dulu dipanggil langsung di sini, menahan render loop
                    // tanpa spinner. spawn_blocking + Screen::Migrating.
                    // `bundle` (identitas LAMA) dibawa ke closure via `Some`
                    // agar migrasi TIDAK menggenerate keypair baru.
                    use tokio::sync::mpsc;
                    let alter_pass = zeroize::Zeroizing::new(app.pass_input.as_bytes().to_vec());
                    let pm_pass = zeroize::Zeroizing::new(app.pm_pass_input.as_bytes().to_vec());
                    let vault_path = app.vault_path.clone();
                    let (tx, rx) = mpsc::unbounded_channel::<CreateComputed>();
                    app.migrate_rx = Some(rx);
                    app.auth_error = None;
                    app.screen = Screen::Migrating;
                    tokio::task::spawn_blocking(move || {
                        let computed = compute_create(vault_path, Some(bundle), alter_pass, pm_pass);
                        let _ = tx.send(computed);
                    });
                }
            }
        }
        _ => {}
    }
    false
}

/// Terapkan hasil migrasi vault ke App — berjalan kembali di main thread
/// setelah spawn_blocking selesai (sama kontrak dengan `apply_create_result`,
/// tapi migrasi juga inject auth key + launch onion service karena vault
/// lama biasanya sudah punya kontak, beda dari registrasi vault kosong baru).
pub(super) fn apply_migrate_result(app: &mut App, computed: CreateComputed) {
    app.migrate_rx = None;
    match computed {
        CreateComputed::Ok(bundle) => {
            app.contacts_key = Some(contacts::derive_contacts_key(&bundle));
            // L-06: simpan juga key KDF lama untuk fallback baca file kontak pra-migrasi.
            app.contacts_key_legacy = Some(contacts::derive_contacts_key_legacy(&bundle));
            app.keys = Some(build_self_keys(&bundle, None));
            app.lock_secrets(); // MEM-1: mlock setelah secret di lokasi final
            refresh_invite(app);
            load_contacts_into(app);
            // SEC-13: inject auth keys + launch onion service dengan kunci kontak.
            // No-op bila bootstrap Tor belum selesai; handler tor_rx memanggil ulang.
            inject_all_client_auth_keys(app);
            trigger_service_launch(app);

            app.pass_input.zeroize();
            app.pm_pass_input.zeroize();
            app.pm_pass_confirm.zeroize();
            app.migration_bundle = None;
            app.migration_phase = 0;
            app.auth_error = None;
            app.init_step = 1;
            app.init_start_tick = app.tick_count;
            app.show_onboard_after_init = false;
            app.screen = Screen::Init;
        }
        CreateComputed::Err(msg) => {
            // `migration_bundle` sudah di-take() sebelum spawn — pada gagal
            // di titik ini hilang permanen (sama seperti kode lama sebelum
            // refactor ini: tak ada jalan pulihkan tanpa restart app, karena
            // KeyBundle sengaja TIDAK Clone — lihat catatan security di
            // compute_create). Vault v1/v2 lama tetap utuh di disk (write
            // atomic temp+rename, gagal sebelum rename tak menyentuh file
            // asli) — restart lalu unlock+migrasi ulang tetap berhasil.
            app.auth_error = Some(msg);
            app.screen = Screen::Migrate;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bug report: registrasi vault baru terasa "stuck" karena 2x Argon2id
    /// (m=64MB) dulu dijalankan langsung di key handler, menahan render loop
    /// tanpa spinner. Fix: `compute_create` jadi fungsi murni yang dipanggil
    /// dari `spawn_blocking` — test ini mengunci bahwa hasilnya tetap benar
    /// (bukan cuma "jadi non-blocking tapi rusak"): file tertulis ke disk,
    /// dan kedua passphrase membuka slot yang sesuai (round-trip penuh via
    /// `vault::open_v3`, bukan cuma cek varian `CreateComputed`).
    #[test]
    fn compute_create_writes_vault_both_slots_open_correctly() {
        let mut path = std::env::temp_dir();
        path.push(format!("alter-test-compute-create-{}", std::process::id()));

        let alter_pass = zeroize::Zeroizing::new(b"passphrase-alter-asli".to_vec());
        let decoy_pass = zeroize::Zeroizing::new(b"passphrase-pm-decoy".to_vec());

        let computed = compute_create(path.clone(), None, alter_pass, decoy_pass);
        let bundle = match computed {
            CreateComputed::Ok(b) => b,
            CreateComputed::Err(e) => panic!("compute_create gagal tak terduga: {e}"),
        };

        let raw = std::fs::read(&path).expect("vault harus tertulis ke disk");
        std::fs::remove_file(&path).ok();
        assert_eq!(raw.len(), vault::VAULT_V3_SIZE, "ukuran vault harus tetap fixed");

        let v3: Box<[u8; vault::VAULT_V3_SIZE]> =
            raw.into_boxed_slice().try_into().unwrap();

        match vault::open_v3(&v3, b"passphrase-alter-asli") {
            vault::VaultOpenResultV3::AlterMode(opened) => {
                assert_eq!(opened.identity.public_key(), bundle.identity.public_key());
            }
            vault::VaultOpenResultV3::PmMode { .. } => {
                panic!("passphrase ALTER harus buka AlterMode, bukan PmMode");
            }
        }

        match vault::open_v3(&v3, b"passphrase-pm-decoy") {
            vault::VaultOpenResultV3::PmMode { .. } => {}
            vault::VaultOpenResultV3::AlterMode(_) => {
                panic!("passphrase decoy PM harus buka PmMode, bukan AlterMode");
            }
        }
    }

    /// Bug serupa juga ada di jalur migrasi v1/v2->v3 (`do_migrate` lama) —
    /// KDF dijalankan langsung di key handler. Fix sama: `compute_create`
    /// dengan `existing_bundle: Some(..)`. Test ini mengunci syarat KRITIS
    /// migrasi: identitas (fingerprint) HARUS dipertahankan, bukan generate
    /// baru — kalau tidak, semua kontak lama putus (mismatch remote_static
    /// saat handshake Noise_IK).
    #[test]
    fn compute_create_with_existing_bundle_preserves_identity() {
        let mut path = std::env::temp_dir();
        path.push(format!("alter-test-compute-migrate-{}", std::process::id()));

        let original = KeyBundle::generate();
        let original_pub_bytes = original.identity.public_key().to_bytes();

        let alter_pass = zeroize::Zeroizing::new(b"passphrase-lama".to_vec());
        let decoy_pass = zeroize::Zeroizing::new(b"passphrase-pm-baru".to_vec());

        let computed = compute_create(path.clone(), Some(original), alter_pass, decoy_pass);
        std::fs::remove_file(&path).ok();

        let bundle = match computed {
            CreateComputed::Ok(b) => b,
            CreateComputed::Err(e) => panic!("compute_create gagal tak terduga: {e}"),
        };
        assert_eq!(
            bundle.identity.public_key().to_bytes(),
            original_pub_bytes,
            "migrasi harus pertahankan identitas lama, bukan generate baru"
        );
    }

    #[test]
    fn compute_create_reports_err_on_unwritable_path() {
        // Parent directory sengaja tak dibuat — write_vault_v3 harus gagal
        // fail-closed (bukan panic), hasilnya CreateComputed::Err (bukan Ok
        // palsu). Portable lintas OS: `write` gagal kalau parent tak ada,
        // baik di Unix maupun Windows.
        let mut path = std::env::temp_dir();
        path.push(format!("alter-test-nonexistent-parent-{}", std::process::id()));
        path.push("vault.key");
        let alter_pass = zeroize::Zeroizing::new(b"a".to_vec());
        let decoy_pass = zeroize::Zeroizing::new(b"b".to_vec());

        let computed = compute_create(path, None, alter_pass, decoy_pass);
        assert!(matches!(computed, CreateComputed::Err(_)));
    }
}
