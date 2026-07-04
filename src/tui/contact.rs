//! Contact management: load, persist, copy invite, inject auth keys.

use std::path::{Path, PathBuf};
use crate::contacts;

use super::app::App;

pub(super) fn contacts_file_path(vault_path: &Path) -> PathBuf {
    let stem = vault_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "alter".to_string());
    vault_path.with_file_name(format!("{stem}-contacts"))
}

pub(super) fn load_contacts_into(app: &mut App) {
    let Some(key) = app.contacts_key else { return };
    let path = contacts_file_path(&app.vault_path);
    // L-06: coba key HKDF baru dulu; kalau gagal (file lama pra-migrasi),
    // fallback ke key KDF lama. `persist_contacts` di akhir menulis ulang
    // dengan key baru bila apa pun berhasil dimuat — migrasi transparan.
    let disk = contacts::load_contacts(&path, &key).ok().or_else(|| {
        app.contacts_key_legacy
            .and_then(|legacy| contacts::load_contacts(&path, &legacy).ok())
    });
    if let Some(disk) = disk {
        let mut merged = disk;
        for c in std::mem::take(&mut app.contacts) {
            if !merged.iter().any(|d| d.ed25519_pub == c.ed25519_pub) {
                merged.insert(0, c);
            }
        }
        app.contacts = merged;
    }
    persist_contacts(app);
}

pub(super) fn persist_contacts(app: &mut App) {
    let Some(key) = app.contacts_key else { return };
    let path = contacts_file_path(&app.vault_path);
    if contacts::save_contacts(&path, &app.contacts, &key).is_err() {
        app.set_notif_warn("Peringatan: gagal menyimpan kontak ke disk.");
    }
}

pub(super) fn copy_invite(app: &mut App) {
    let invite = match &app.keys {
        Some(k) => k.invite.clone(),
        None => return,
    };
    // LEAK-2: invite bukan rahasia tapi men-deanonim (pubkey + onion) → tetap
    // dikecualikan dari clipboard history/cloud. Tanpa auto-clear: user perlu
    // waktu mem-paste ke kontak.
    super::clipboard::copy_public(app, invite, "Identity");
}

/// SEC-13: inject our client auth secret ke keystore arti untuk semua kontak
/// yang punya onion address. Client-level — tidak butuh onion service kita
/// berjalan, cukup TorClient ter-bootstrap. Fire-and-forget — tidak memblok.
pub(super) fn inject_all_client_auth_keys(app: &App) {
    let Some(client) = app.tor_client.clone() else { return };
    let Some(keys) = &app.keys else { return };
    let our_secret = keys.tor_client_auth_secret;

    let targets: Vec<String> = app.contacts.iter().filter_map(|c| c.onion.clone()).collect();
    if targets.is_empty() {
        return;
    }

    tokio::spawn(async move {
        for onion in targets {
            let _ = crate::transport::tor::register_client_auth_key_with(&client, &onion, our_secret);
        }
    });
}

/// SEC-13: launch (atau relaunch) onion service dengan semua tor_client_auth_pub
/// dari kontak sebagai restricted discovery keys.
///
/// Dipanggil saat: (1) vault selesai unlock/create, (2) bootstrap Tor selesai,
/// (3) kontak baru dengan cap ditambah. Guard internal: no-op bila client belum
/// bootstrap, vault belum unlock, atau launch lain masih berjalan — pemanggil
/// tidak perlu mengecek prasyarat sendiri.
///
/// Service lama (bila ada) DI-DROP dulu sebelum yang baru di-launch: onion
/// service dengan nickname sama berbagi lock file state; dua instance hidup
/// bersamaan gagal `LocalResourceAlreadyInUse` (bug restart lama).
pub(super) fn trigger_service_launch(app: &mut App) {
    let Some(client) = app.tor_client.clone() else { return };
    if app.keys.is_none() || app.tor_service_pending {
        return;
    }

    let auth_keys: Vec<[u8; 32]> = app
        .contacts
        .iter()
        .filter_map(|c| c.tor_client_auth_pub)
        .collect();

    // take() — App tidak boleh menyimpan referensi ke service lama, kalau
    // tidak lock lama tidak pernah terlepas dan relaunch selalu gagal.
    let old = app.tor.take();
    app.tor_service_pending = true;
    if old.is_some() {
        app.tor_restarting = true;
        app.set_notif_info("Onion service dimuat ulang (restricted discovery)…");
    } else {
        app.tor_connecting = true;
        // Fase lanjutan dari bootstrap client (mod.rs) — jangan timpa start_tick
        // bila sudah ada, supaya elapsed time di UI dihitung dari awal proses
        // (bootstrap+launch), bukan cuma sub-fase launch service.
        app.tor_connecting_start_tick.get_or_insert(app.tick_count);
        app.set_notif_info("Menyiapkan onion service…");
    }
    // NET-3: tanpa kontak ber-restricted-discovery, descriptor onion dipublish
    // PUBLIK ke HSDir (kehadiran service bisa terdeteksi). Surface, jangan senyap.
    if auth_keys.is_empty() {
        app.set_notif_warn(
            "[!] Descriptor onion PUBLIK (belum ada kontak restricted) — tambah kontak untuk sembunyikan kehadiran.",
        );
    }

    let tx = app.tor_restart_result_tx.clone();
    tokio::spawn(async move {
        drop(old); // lepas service lama sebelum launch (teardown async, ada retry di launch_service)
        let result = crate::transport::tor::TorContext::launch_service(client, "alter-room", &auth_keys)
            .await
            .map_err(|e| e.to_string());
        let _ = tx.send(result);
    });
}
