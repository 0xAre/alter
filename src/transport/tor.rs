//! Tor transport (M2/M5) — onion service hosting + connect via arti-client.
//!
//! Setiap peer menjalankan satu onion service persisten (alamat stabil, disimpan
//! di state dir arti). Alamat .onion dibagikan via invite code.
//!
//! M5 (SEC-13): restricted discovery — onion service dikonfigurasi dengan daftar
//! static keys sehingga hanya kontak yang sudah dikenal (yang punya x25519 keypair
//! kita) yang bisa menemukan/decrypt descriptor.
//!
//! Client-side: sebelum dial, inject our secret auth key ke keystore arti agar
//! arti bisa decrypt descriptor peer yang restricted.

use std::sync::Arc;
use std::time::Duration;

use arti_client::config::CfgPath;
use arti_client::{DataStream, TorClient, TorClientConfig};
use futures::StreamExt as _;
use safelog::DisplayRedacted as _;
use tokio::sync::{mpsc, watch, Mutex};
use tor_cell::relaycell::msg::Connected;
use tor_error::{ErrorKind, HasKind as _};
use tor_hscrypto::pk::HsClientDescEncSecretKey;
use tor_hsservice::config::OnionServiceConfigBuilder;
use tor_hsservice::{handle_rend_requests, RunningOnionService};
use tor_llcrypto::pk::curve25519;
use tor_rtcompat::PreferredRuntime;

use crate::error::Error;

/// Virtual port yang dipakai initiator saat connect ke onion peer.
pub const TOR_VIRTUAL_PORT: u16 = 9999;

/// TorClient yang sudah ter-bootstrap tapi belum menjalankan onion service.
///
/// Bootstrap (30-60 dtk, butuh jaringan) dipisah dari launch service supaya
/// service bisa di-launch SEKALI dengan daftar authorized keys yang benar —
/// bukan launch publik dulu lalu restart (pola lama yang menyebabkan tabrakan
/// lock file `LocalResourceAlreadyInUse` antar dua instance service).
pub type BootstrappedTor = Arc<TorClient<PreferredRuntime>>;

/// Konteks Tor aktif: client ter-bootstrap + onion service kita yang berjalan.
pub struct TorContext {
    client: BootstrappedTor,
    _service: Arc<RunningOnionService>,
    pub onion_address: String,
    incoming: Mutex<mpsc::Receiver<DataStream>>,
    /// CX (v0.7): apakah onion service *diyakini* fully reachable — descriptor
    /// ter-publish & intro points siap (`State::Running`/`DegradedReachable`
    /// dari status_events arti). `launch_onion_service()` return ≠ reachable:
    /// publikasi descriptor berlanjut 1-2 menit setelahnya, dan badge ONLINE
    /// yang menyala sebelum itu membuat user dial prematur.
    reachable: watch::Receiver<bool>,
}

/// NET-4: batas antrian stream masuk. Channel bounded memberi backpressure ke
/// accept loop sehingga peer jahat tak bisa membanjiri sirkuit rendezvous dan
/// menguras memori (dulu `unbounded_channel`).
const INCOMING_QUEUE_CAP: usize = 8;

/// Inject client auth secret key ke keystore arti untuk satu onion address.
///
/// Client-level (tidak butuh onion service kita berjalan) — bisa dipanggil
/// begitu bootstrap selesai. Injeksi idempoten — aman dipanggil berulang kali.
pub fn register_client_auth_key_with(
    client: &TorClient<PreferredRuntime>,
    onion_host: &str,
    our_secret_seed: [u8; 32],
) -> Result<(), Error> {
    use std::str::FromStr as _;
    let hsid = arti_client::HsId::from_str(onion_host)
        .map_err(|e| Error::Tor(format!("alamat onion tidak valid: {e}")))?;
    let secret: HsClientDescEncSecretKey =
        curve25519::StaticSecret::from(our_secret_seed).into();
    client
        .insert_service_discovery_key(
            arti_client::KeystoreSelector::Primary,
            hsid,
            secret,
        )
        .map(|_| ())
        // L-03: jangan teruskan pesan mentah dari keystore arti — bisa memuat
        // path filesystem internal (lokasi keystore).
        .map_err(|_| Error::Tor("gagal mendaftarkan kunci client-auth Tor".into()))
}

impl TorContext {
    /// Bootstrap TorClient saja — tanpa onion service.
    pub async fn bootstrap(cache_dir: &str, state_dir: &str) -> Result<BootstrappedTor, Error> {
        let mut builder = TorClientConfig::builder();
        builder
            .storage()
            .cache_dir(CfgPath::new(cache_dir.to_string()))
            .state_dir(CfgPath::new(state_dir.to_string()));
        // L-03: pesan generik — validasi config & bootstrap arti bisa memuat
        // path absolut cache_dir/state_dir (mis. via fs-mistrust permission
        // check) yang menyingkap lokasi/username di disk.
        let config = builder
            .build()
            .map_err(|_| Error::Tor("konfigurasi Tor tidak valid".into()))?;

        TorClient::create_bootstrapped(config)
            .await
            .map_err(|_| Error::Tor("bootstrap Tor gagal".into()))
    }

    /// Bootstrap Tor, launch onion service, mulai accept loop.
    ///
    /// Dipakai jalur sinkron (subcommand `id`). TUI memakai `bootstrap()` +
    /// `launch_service()` terpisah agar service langsung lahir dengan
    /// authorized keys yang benar.
    ///
    /// `authorized_keys`: daftar x25519 pubkeys kontak yang diizinkan mendekripsi
    /// descriptor kita (restricted discovery). Kosong = descriptor publik.
    pub async fn launch(
        cache_dir: &str,
        state_dir: &str,
        nickname: &str,
        authorized_keys: &[[u8; 32]],
    ) -> Result<Arc<Self>, Error> {
        let client = Self::bootstrap(cache_dir, state_dir).await?;
        Self::launch_service(client, nickname, authorized_keys).await
    }

    /// Inject client auth secret key ke keystore arti untuk satu onion address.
    ///
    /// Harus dipanggil sebelum melakukan dial ke onion peer yang punya restricted
    /// discovery aktif. Injeksi idempoten — aman dipanggil berulang kali.
    pub async fn register_client_auth_key(
        &self,
        onion_host: &str,
        our_secret_seed: [u8; 32],
    ) -> Result<(), Error> {
        register_client_auth_key_with(&self.client, onion_host, our_secret_seed)
    }

    /// Connect ke onion peer via Tor (sebagai initiator).
    pub async fn connect(&self, onion_host: &str, port: u16) -> Result<DataStream, Error> {
        self.client
            .connect((onion_host.to_string(), port))
            .await
            // L-03: pesan generik, bukan detail internal arti-client.
            .map_err(|_| Error::Tor("gagal terhubung via Tor".into()))
    }

    /// Tunggu stream masuk berikutnya dengan timeout.
    pub async fn accept_timeout(&self, timeout: Duration) -> Option<DataStream> {
        let mut rx = self.incoming.lock().await;
        tokio::time::timeout(timeout, rx.recv()).await.ok().flatten()
    }

    /// CX (v0.7): apakah onion service diyakini fully reachable oleh klien
    /// (descriptor ter-publish, intro points siap). `false` = service berjalan
    /// tapi peer kemungkinan besar belum bisa menemukannya (fase publikasi).
    ///
    /// Nilai berasal dari `status_events()` arti; bila stream status berhenti,
    /// nilai terakhir dipertahankan (best-effort, bukan jaminan dua arah —
    /// arti sendiri menyebut ini "believed to be reachable").
    pub fn service_reachable(&self) -> bool {
        *self.reachable.borrow()
    }

    /// Launch onion service pada client yang sudah ter-bootstrap.
    ///
    /// Pemanggil WAJIB memastikan tidak ada `TorContext` lain (nickname sama)
    /// yang masih hidup — onion service dengan nickname sama berbagi lock file
    /// state (mis. IPT replay log); dua instance bersamaan gagal dengan
    /// `LocalResourceAlreadyInUse`. Drop dulu context lama sebelum memanggil ini.
    pub async fn launch_service(
        client: BootstrappedTor,
        nickname: &str,
        authorized_keys: &[[u8; 32]],
    ) -> Result<Arc<Self>, Error> {
        let parsed_nick = nickname
            .parse()
            .map_err(|e| Error::Tor(format!("nickname tidak valid: {e}")))?;

        let svc_cfg = build_service_config(parsed_nick, authorized_keys)?;

        // Teardown service lama (termasuk lock file IPT replay log) dijalankan
        // secara async oleh reactor arti di background — tidak instan setelah
        // Arc<TorContext> lama di-drop. Retry ringan di sini meniru retry
        // internal arti-client sendiri untuk error kind yang identik (lihat
        // TorClientBuilder::create_unbootstrapped_inner di arti-client).
        const MAX_ATTEMPTS: u32 = 30;
        const RETRY_DELAY: Duration = Duration::from_millis(500);

        let mut launch_result = client.launch_onion_service(svc_cfg.clone());
        for _ in 1..MAX_ATTEMPTS {
            match &launch_result {
                Err(e) if e.kind() == ErrorKind::LocalResourceAlreadyInUse => {
                    tokio::time::sleep(RETRY_DELAY).await;
                    launch_result = client.launch_onion_service(svc_cfg.clone());
                }
                _ => break,
            }
        }

        // L-03: pesan generik — error launch bisa memuat path lock file
        // (state_dir), sesuai komentar di atas soal IPT replay log.
        let (service, rend_stream) = launch_result
            .map_err(|_| Error::Tor("gagal menjalankan onion service".into()))?
            .ok_or_else(|| Error::Tor("onion service disabled di config".into()))?;

        let onion_address = service
            .onion_address()
            .ok_or_else(|| Error::Tor("alamat onion belum tersedia".into()))?
            .display_unredacted()
            .to_string();

        let (in_tx, in_rx) = mpsc::channel::<DataStream>(INCOMING_QUEUE_CAP);
        tokio::spawn(async move {
            let mut streams = Box::pin(handle_rend_requests(rend_stream));
            while let Some(req) = streams.next().await {
                match req.accept(Connected::new_empty()).await {
                    // NET-4: bounded channel → backpressure. Bila antrian penuh
                    // (konsumen belum menarik), stream baru di-drop (ditutup)
                    // alih-alih menumpuk tanpa batas di memori.
                    Ok(ds) => match in_tx.try_send(ds) {
                        Ok(()) => {}
                        Err(mpsc::error::TrySendError::Closed(_)) => break,
                        Err(mpsc::error::TrySendError::Full(_)) => continue, // drop kelebihan
                    },
                    Err(_) => continue,
                }
            }
        });

        // CX (v0.7): pantau status service → flag reachable. Stream status
        // adalah watch receiver mandiri (tidak meminjam service); task berhenti
        // sendiri saat service di-drop (stream berakhir) atau TorContext
        // di-drop (send gagal). Nilai awal diambil dari status saat ini.
        let (reach_tx, reach_rx) =
            watch::channel(service.status().state().is_fully_reachable());
        let mut status_stream = service.status_events();
        tokio::spawn(async move {
            while let Some(st) = status_stream.next().await {
                if reach_tx.send(st.state().is_fully_reachable()).is_err() {
                    break;
                }
            }
        });

        Ok(Arc::new(Self {
            client,
            _service: service,
            onion_address,
            incoming: Mutex::new(in_rx),
            reachable: reach_rx,
        }))
    }
}

fn build_service_config(
    nickname: tor_hsservice::HsNickname,
    authorized_keys: &[[u8; 32]],
) -> Result<tor_hsservice::config::OnionServiceConfig, Error> {
    let mut svc_builder = OnionServiceConfigBuilder::default();
    svc_builder.nickname(nickname);

    if !authorized_keys.is_empty() {
        use tor_hscrypto::pk::HsClientDescEncKey;
        use tor_hsservice::config::restricted_discovery::HsClientNickname;

        let rd = svc_builder.restricted_discovery();
        rd.enabled(true);
        for (i, key_bytes) in authorized_keys.iter().enumerate() {
            let nick: HsClientNickname = format!("client-{i}")
                .parse()
                .map_err(|e| Error::Tor(format!("nickname restricted_discovery tidak valid: {e}")))?;
            let enc_key: HsClientDescEncKey = curve25519::PublicKey::from(*key_bytes).into();
            rd.static_keys().access().push((nick, enc_key));
        }
    }

    // L-03: pesan generik, bukan detail validasi internal arti-client.
    svc_builder
        .build()
        .map_err(|_| Error::Tor("konfigurasi onion service tidak valid".into()))
}
