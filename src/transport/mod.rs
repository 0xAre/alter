//! Transport layer: framing, LAN discovery, Tor, dan orkestrasi koneksi.
//!
//! M1: LAN (mDNS + direct TCP).
//! M2: Tor onion service via arti-client, dengan fallback LAN-first → Tor.
//! M5 (SEC-13): sebelum dial, inject our client auth key ke keystore arti.

pub mod frame;
pub mod lan;
pub mod obfs4;
pub mod tor;

use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use arti_client::DataStream;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

use crate::error::Error;
use tor::TorContext;

const LAN_AUTO_TIMEOUT: Duration = Duration::from_secs(3);

// NET-6: jendela tunggu byte pertama sebelum melepas koneksi & lanjut accept()
// lagi. Attacker yang connect lalu diam (silent-hold, "koneksi pertama
// menang") tidak lagi memonopoli slot responder selamanya — koneksi yang diam
// melebihi jendela ini dibuang, accept() diulang untuk menerima peer berikutnya.
const ACCEPT_IDLE_TIMEOUT: Duration = Duration::from_secs(10);

/// Terima koneksi TCP berulang sampai satu koneksi menunjukkan tanda hidup
/// (byte pertama tiba, atau ditutup) dalam `ACCEPT_IDLE_TIMEOUT` — mitigasi
/// NET-6. Koneksi yang connect lalu diam total dibuang tanpa diserahkan ke
/// pemanggil, supaya peer sah berikutnya tetap bisa diterima.
async fn accept_live(listener: &TcpListener) -> Result<TcpStream, Error> {
    accept_live_with_timeout(listener, ACCEPT_IDLE_TIMEOUT).await
}

/// Parameterized by timeout supaya bisa diuji cepat (lihat `#[cfg(test)]`)
/// tanpa menunggu `ACCEPT_IDLE_TIMEOUT` (10 dtk) sungguhan.
async fn accept_live_with_timeout(
    listener: &TcpListener,
    idle_timeout: Duration,
) -> Result<TcpStream, Error> {
    loop {
        let (stream, _peer) = listener.accept().await?;
        let mut probe = [0u8; 1];
        match tokio::time::timeout(idle_timeout, stream.peek(&mut probe)).await {
            // Ada data, EOF, atau error socket — bukan "diam" — serahkan ke
            // pemanggil (handshake Noise yang akan verifikasi/fail-closed).
            Ok(_) => return Ok(stream),
            // Timeout: koneksi diam melebihi jendela — buang, accept() lagi.
            Err(_) => continue,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Initiator,
    Responder,
}

/// CX (v0.7): fase pembentukan koneksi, dilaporkan best-effort ke UI.
///
/// Fakta lokal — apa yang sedang dilakukan proses INI — bukan klaim tentang
/// kondisi peer ("peer offline" tidak bisa dibuktikan dari gagal dial: bisa
/// descriptor belum publish, peer belum buka room, atau jaringan).
///
/// Emisi WAJIB fire-and-forget (`let _ = tx.send(..)`, tanpa `.await`) supaya
/// timing race LAN∥Tor di `establish()` tidak berubah sedikit pun.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EstablishPhase {
    /// mDNS browse/advertise aktif (hanya bila LAN enabled).
    LanSearching,
    /// Initiator: percobaan dial Tor ke-N (mulai dari 1).
    TorDialing { attempt: u32 },
    /// Responder: onion service siap, menunggu peer melakukan rendezvous.
    TorWaitingPeer,
}

#[derive(Clone, Copy, Debug)]
pub enum LanMode {
    Auto,
    Listen(u16),
    Dial(SocketAddr),
    #[allow(dead_code)]
    Off,
}

/// M10 (OQ-3): stream yang byte pertamanya sudah terlanjur dibaca saat
/// liveness-check (`first_byte_within`) — byte itu diserahkan kembali ke
/// pembaca pertama supaya frame handshake Noise tetap utuh.
pub struct PrefixedStream<S> {
    inner: S,
    prefix: Option<u8>,
}

impl<S> PrefixedStream<S> {
    fn new(inner: S, prefix: Option<u8>) -> Self {
        Self { inner, prefix }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for PrefixedStream<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        if let Some(b) = this.prefix {
            if buf.remaining() == 0 {
                return Poll::Ready(Ok(()));
            }
            this.prefix = None;
            buf.put_slice(&[b]);
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut this.inner).poll_read(cx, buf)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for PrefixedStream<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

#[allow(clippy::large_enum_variant)] // dua varian stream, dipakai langsung (bukan koleksi)
pub enum Conn {
    Tcp(TcpStream),
    Tor(PrefixedStream<DataStream>),
}

impl Conn {
    /// M10: apakah koneksi ini lewat Tor? Dial Tor yang sukses = onion service
    /// peer reachable = aplikasi peer sedang berjalan — dasar presence derivat.
    pub fn is_tor(&self) -> bool {
        matches!(self, Conn::Tor(_))
    }
}

impl AsyncRead for Conn {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Conn::Tcp(s) => Pin::new(s).poll_read(cx, buf),
            Conn::Tor(s) => Pin::new(s).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Conn {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        match self.get_mut() {
            Conn::Tcp(s) => Pin::new(s).poll_write(cx, buf),
            Conn::Tor(s) => Pin::new(s).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Conn::Tcp(s) => Pin::new(s).poll_flush(cx),
            Conn::Tor(s) => Pin::new(s).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Conn::Tcp(s) => Pin::new(s).poll_shutdown(cx),
            Conn::Tor(s) => Pin::new(s).poll_shutdown(cx),
        }
    }
}

/// M10 (OQ-3): liveness-check satu stream — baca byte pertama dalam jendela
/// `idle`. `None` = stream bangkai (EOF/error) atau diam (silent) → layak
/// dibuang. `Some(b)` = hidup; byte `b` WAJIB dikembalikan ke pembaca lewat
/// [`PrefixedStream`] agar frame handshake tidak cacat.
async fn first_byte_within<S: AsyncRead + Unpin>(stream: &mut S, idle: Duration) -> Option<u8> {
    use tokio::io::AsyncReadExt as _;
    let mut b = [0u8; 1];
    match tokio::time::timeout(idle, stream.read(&mut b)).await {
        Ok(Ok(1)) => Some(b[0]),
        // EOF (Ok(0)) / error socket → bangkai; timeout → diam. Dua-duanya buang.
        _ => None,
    }
}

/// M10 (OQ-3): padanan `accept_live` (NET-6) untuk jalur Tor. Antrian stream
/// masuk (`INCOMING_QUEUE_CAP`) bisa berisi bangkai — initiator yang menyerah
/// (handshake timeout 120s) atau kontak yang batal connect meninggalkan stream
/// mati yang, tanpa drain ini, diserahkan ke handshake dan menggagalkan sesi
/// responder. Loop: ambil stream, cek hidup dalam `ACCEPT_IDLE_TIMEOUT`,
/// buang yang mati/diam, terus sampai `total` habis.
///
/// Bonus M10: stream initiator yang MASIH menunggu (dalam jendela handshake
/// 120 detiknya) sudah membawa byte pertama Noise msg1 — langsung lolos cek
/// dan handshake selesai, sehingga "peer masuk room duluan lalu kita menyusul
/// ≤2 menit kemudian" kini tersambung, bukan gagal.
async fn tor_accept_live(tor: &Arc<TorContext>, total: Duration) -> Option<Conn> {
    let deadline = tokio::time::Instant::now() + total;
    loop {
        let now = tokio::time::Instant::now();
        // tokio::time::Instant::duration_since men-saturasi ke nol (tidak panic).
        let remaining = deadline.duration_since(now);
        if remaining.is_zero() {
            return None;
        }
        let mut ds = tor.accept_timeout(remaining).await?;
        let window = ACCEPT_IDLE_TIMEOUT.min(remaining);
        match first_byte_within(&mut ds, window).await {
            Some(b) => return Some(Conn::Tor(PrefixedStream::new(ds, Some(b)))),
            None => continue, // bangkai/diam → buang, ambil antrian berikutnya
        }
    }
}

fn role_from_fp(my_fp: &str, target_fp: &str) -> Role {
    if my_fp < target_fp {
        Role::Initiator
    } else {
        Role::Responder
    }
}

// Publikasi descriptor onion service baru bisa makan ~1-2 menit setelah launch;
// jendela 5 menit memberi ruang untuk itu + koordinasi dua user menekan Enter.
const TOR_DIAL_TOTAL_TIMEOUT: Duration = Duration::from_secs(300);
const TOR_ACCEPT_TIMEOUT: Duration = Duration::from_secs(300);

/// Bangun koneksi ke peer dengan fallback LAN-first → Tor.
///
/// `our_tor_auth_secret`: secret seed kunci client auth kita (SEC-13). Dipakai
/// untuk inject ke keystore arti sebelum dial ke onion peer yang punya
/// restricted discovery. Wajib diisi bila online; None berarti tidak di-inject.
///
/// `progress`: kanal opsional pelaporan [`EstablishPhase`] ke UI. Best-effort:
/// receiver yang di-drop tidak mempengaruhi jalannya koneksi sama sekali.
pub async fn establish(
    my_fp: &str,
    target_fp: &str,
    lan: LanMode,
    onion: Option<&str>,
    tor: Option<&Arc<TorContext>>,
    our_tor_auth_secret: Option<[u8; 32]>,
    progress: Option<mpsc::UnboundedSender<EstablishPhase>>,
) -> Result<(Conn, Role), Error> {
    let role = match lan {
        LanMode::Dial(_) => Role::Initiator,
        LanMode::Listen(_) => Role::Responder,
        LanMode::Auto | LanMode::Off => role_from_fp(my_fp, target_fp),
    };

    let lan_enabled = !matches!(lan, LanMode::Off);
    let tor_available = tor.is_some() && onion.is_some();

    // Bila keduanya tersedia, race LAN dan Tor secara paralel — siapa cepat
    // dia menang. Menghilangkan latensi 3 detik LAN_AUTO_TIMEOUT yang dulu
    // selalu ditunggu sebelum fallback ke Tor.
    if lan_enabled && tor_available {
        let tor = tor.unwrap();
        let host = onion.unwrap();

        // SEC-13: inject client auth key sebelum race dimulai.
        if role == Role::Initiator {
            if let Some(secret) = our_tor_auth_secret {
                let _ = tor.register_client_auth_key(host, secret).await;
            }
        }

        // CX: fase awal — LAN mulai mencari. Event Tor menyusul dari tor_fut
        // dan menimpanya di UI (jalur Tor adalah tahap yang panjang).
        if let Some(tx) = &progress {
            let _ = tx.send(EstablishPhase::LanSearching);
        }

        let lan_fut = async {
            try_lan(role, my_fp, target_fp, lan, Some(LAN_AUTO_TIMEOUT))
                .await
                .map(Conn::Tcp)
        };

        let tor_fut = async {
            match role {
                Role::Initiator => {
                    tor_dial_with_retry(tor, host, progress.as_ref())
                        .await
                        .map(|ds| Conn::Tor(PrefixedStream::new(ds, None)))
                }
                Role::Responder => {
                    if let Some(tx) = &progress {
                        let _ = tx.send(EstablishPhase::TorWaitingPeer);
                    }
                    // M10 (OQ-3): drain stream bangkai, jangan serahkan ke handshake.
                    tor_accept_live(tor, TOR_ACCEPT_TIMEOUT)
                        .await
                        .ok_or(Error::ConnectionClosed)
                }
            }
        };

        // `pin!` kedua future agar bisa dipakai di `select!`.
        tokio::pin!(lan_fut, tor_fut);

        // Race: siapa selesai duluan dengan Ok, langsung dipakai.
        // Bila satu gagal, tunggu yang lain. Bila dua-duanya gagal,
        // kembalikan error terakhir.
        let mut lan_done = false;
        let mut tor_done = false;
        let mut lan_err: Option<Error> = None;
        let mut tor_err: Option<Error> = None;

        loop {
            tokio::select! {
                result = &mut lan_fut, if !lan_done => {
                    lan_done = true;
                    match result {
                        Ok(conn) => return Ok((conn, role)),
                        Err(e) => {
                            lan_err = Some(e);
                            if tor_done {
                                return Err(tor_err.or(lan_err).unwrap_or(Error::ConnectionClosed));
                            }
                        }
                    }
                }
                result = &mut tor_fut, if !tor_done => {
                    tor_done = true;
                    match result {
                        Ok(conn) => return Ok((conn, role)),
                        Err(e) => {
                            tor_err = Some(e);
                            if lan_done {
                                return Err(lan_err.or(tor_err).unwrap_or(Error::ConnectionClosed));
                            }
                        }
                    }
                }
            }
        }
    }

    // Hanya LAN tersedia (Tor tidak aktif / tidak ada onion address).
    if lan_enabled {
        if let Some(tx) = &progress {
            let _ = tx.send(EstablishPhase::LanSearching);
        }
        match try_lan(role, my_fp, target_fp, lan, None).await {
            Ok(tcp) => return Ok((Conn::Tcp(tcp), role)),
            Err(e) => {
                if !tor_available {
                    return Err(e);
                }
            }
        }
    }

    // Hanya Tor tersedia (LAN dimatikan).
    let tor = tor.ok_or_else(|| Error::Tor("Tor tidak aktif".into()))?;
    let host = onion.ok_or_else(|| Error::Tor("kontak tidak punya onion address".into()))?;
    // SEC-13: inject our client auth key sebelum dial.
    if role == Role::Initiator {
        if let Some(secret) = our_tor_auth_secret {
            let _ = tor.register_client_auth_key(host, secret).await;
        }
    }
    match role {
        Role::Initiator => {
            tor_dial_with_retry(tor, host, progress.as_ref())
                .await
                .map(|ds| (Conn::Tor(PrefixedStream::new(ds, None)), role))
        }
        Role::Responder => {
            if let Some(tx) = &progress {
                let _ = tx.send(EstablishPhase::TorWaitingPeer);
            }
            // M10 (OQ-3): drain stream bangkai, jangan serahkan ke handshake.
            let conn = tor_accept_live(tor, TOR_ACCEPT_TIMEOUT)
                .await
                .ok_or(Error::ConnectionClosed)?;
            Ok((conn, role))
        }
    }
}

// CX-D04: cap backoff dial. Dulu 30s — dirapatkan ke 15s supaya jendela
// "descriptor peer sudah publish tapi dialer sedang tidur panjang" maksimal
// 15 dtk, bukan 30. Deadline total (TOR_DIAL_TOTAL_TIMEOUT) TIDAK berubah;
// ini murni pacing retry, bukan timeout keamanan.
const TOR_DIAL_MAX_DELAY: Duration = Duration::from_secs(15);

/// Delay retry berikutnya: eksponensial ×2, dipangkas di [`TOR_DIAL_MAX_DELAY`].
fn next_dial_backoff(delay: Duration) -> Duration {
    delay.saturating_mul(2).min(TOR_DIAL_MAX_DELAY)
}

async fn tor_dial_with_retry(
    tor: &Arc<TorContext>,
    host: &str,
    progress: Option<&mpsc::UnboundedSender<EstablishPhase>>,
) -> Result<DataStream, Error> {
    let deadline = tokio::time::Instant::now() + TOR_DIAL_TOTAL_TIMEOUT;
    // Exponential backoff: mulai cepat (2s) lalu melambat (maks 15s).
    // Retry pertama lebih cepat dari fixed 8s lama — optimal untuk kasus
    // descriptor sudah ada tapi circuit belum stabil.
    let mut delay = Duration::from_secs(2);
    let mut attempt: u32 = 0;

    loop {
        attempt += 1;
        if let Some(tx) = progress {
            let _ = tx.send(EstablishPhase::TorDialing { attempt });
        }
        match tor.connect(host, tor::TOR_VIRTUAL_PORT).await {
            Ok(ds) => return Ok(ds),
            Err(e) => {
                if tokio::time::Instant::now() + delay > deadline {
                    return Err(e);
                }
                tokio::time::sleep(delay).await;
                delay = next_dial_backoff(delay);
            }
        }
    }
}

async fn try_lan(
    role: Role,
    my_fp: &str,
    target_fp: &str,
    lan: LanMode,
    timeout: Option<Duration>,
) -> Result<TcpStream, Error> {
    let fut = async {
        match lan {
            LanMode::Dial(addr) => TcpStream::connect(addr).await.map_err(Error::Io),
            LanMode::Listen(port) => {
                // NET-6: samakan dengan lan_auto — bind ke IP LAN spesifik
                // bila diketahui, bukan 0.0.0.0 yang mengekspos semua
                // interface (termasuk VPN/publik). Fallback 0.0.0.0.
                let listener = match lan::local_lan_ips().first() {
                    Some(ip) => TcpListener::bind((*ip, port)).await?,
                    None => TcpListener::bind(("0.0.0.0", port)).await?,
                };
                accept_live(&listener).await
            }
            LanMode::Auto => lan_auto(role, my_fp, target_fp).await,
            LanMode::Off => Err(Error::ConnectionClosed),
        }
    };

    let stream = match timeout {
        Some(d) => tokio::time::timeout(d, fut)
            .await
            .map_err(|_| Error::ConnectionClosed)??,
        None => fut.await?,
    };

    // P5: Disable Nagle's algorithm untuk mengurangi latensi small writes
    // di jalur LAN (misalnya saat mengirim chat message per keystroke atau ping).
    let _ = stream.set_nodelay(true);
    Ok(stream)
}

async fn lan_auto(role: Role, my_fp: &str, target_fp: &str) -> Result<TcpStream, Error> {
    let daemon = lan::new_daemon()?;
    match role {
        Role::Responder => {
            // NET-6: ikat ke IP LAN spesifik bila diketahui, bukan 0.0.0.0 yang
            // mengekspos SEMUA interface (termasuk VPN/publik). Fallback 0.0.0.0.
            let listener = match lan::local_lan_ips().first() {
                Some(ip) => TcpListener::bind((*ip, 0)).await?,
                None => TcpListener::bind("0.0.0.0:0").await?,
            };
            let port = listener.local_addr()?.port();
            lan::advertise(&daemon, my_fp, port)?;
            // NET-6: loop-accept-until-live, bukan accept() tunggal.
            let stream = accept_live(&listener).await?;
            let _ = daemon.shutdown();
            Ok(stream)
        }
        Role::Initiator => {
            let (tx, mut rx) = mpsc::unbounded_channel();
            lan::spawn_browse(&daemon, tx)?;
            let mut tried = std::collections::HashSet::new();
            let mut last_err = None;
            loop {
                match rx.recv().await {
                    Some(peer) if peer.fingerprint == target_fp => {
                        if !tried.insert(peer.addr) {
                            continue;
                        }
                        match TcpStream::connect(peer.addr).await {
                            Ok(stream) => {
                                let _ = daemon.shutdown();
                                return Ok(stream);
                            }
                            Err(e) => {
                                last_err = Some(Error::Io(e));
                                continue;
                            }
                        }
                    }
                    Some(_) => continue,
                    None => return Err(last_err.unwrap_or(Error::ConnectionClosed)),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// NET-6: koneksi yang connect lalu diam melebihi jendela idle harus
    /// dibuang oleh `accept_live`, dan loop lanjut menerima koneksi
    /// berikutnya yang benar-benar mengirim data — bukan macet di koneksi
    /// pertama yang diam ("koneksi pertama menang").
    #[tokio::test]
    async fn accept_live_drops_silent_connection_and_accepts_next() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let idle_timeout = Duration::from_millis(50);

        let accept_task =
            tokio::spawn(async move { accept_live_with_timeout(&listener, idle_timeout).await });

        // Koneksi 1: connect lalu diam total (silent-hold attacker).
        let _silent = TcpStream::connect(addr).await.unwrap();

        // Koneksi 2: connect lalu langsung kirim data (peer sah).
        let mut live = TcpStream::connect(addr).await.unwrap();
        tokio::io::AsyncWriteExt::write_all(&mut live, b"hello").await.unwrap();

        let mut accepted = tokio::time::timeout(Duration::from_secs(5), accept_task)
            .await
            .expect("accept_live tidak boleh macet menunggu koneksi diam")
            .unwrap()
            .expect("harus berhasil menerima koneksi kedua yang hidup");

        // Verifikasi stream yang diserahkan adalah koneksi KEDUA (yang mengirim
        // data "hello"), bukan koneksi pertama yang diam.
        let mut buf = [0u8; 5];
        tokio::io::AsyncReadExt::read_exact(&mut accepted, &mut buf).await.unwrap();
        assert_eq!(&buf, b"hello");
    }

    /// M10 (OQ-3): liveness-check harus membedakan tiga nasib stream —
    /// bangkai (EOF) dan diam (silent) dibuang, yang hidup dikembalikan
    /// beserta byte pertamanya.
    #[tokio::test]
    async fn first_byte_within_distinguishes_dead_silent_and_live_streams() {
        let idle = Duration::from_millis(50);

        // Bangkai: sisi lawan langsung ditutup → EOF → None (cepat, tanpa
        // menunggu jendela idle penuh).
        let (mut dead, dead_peer) = tokio::io::duplex(64);
        drop(dead_peer);
        assert_eq!(first_byte_within(&mut dead, Duration::from_secs(5)).await, None);

        // Diam: sisi lawan hidup tapi tidak mengirim apa pun → timeout → None.
        let (mut silent, _silent_peer) = tokio::io::duplex(64);
        assert_eq!(first_byte_within(&mut silent, idle).await, None);

        // Hidup: sisi lawan mengirim data → byte pertama kembali.
        let (mut live, mut live_peer) = tokio::io::duplex(64);
        tokio::io::AsyncWriteExt::write_all(&mut live_peer, b"xyz").await.unwrap();
        assert_eq!(first_byte_within(&mut live, Duration::from_secs(5)).await, Some(b'x'));
    }

    /// M10 (OQ-3): byte yang terbaca saat liveness-check TIDAK boleh hilang —
    /// PrefixedStream menyerahkannya kembali sebelum data berikutnya, sehingga
    /// frame handshake Noise tetap utuh byte-per-byte.
    #[tokio::test]
    async fn prefixed_stream_returns_liveness_byte_first_then_rest() {
        let (mut a, mut b) = tokio::io::duplex(64);
        tokio::io::AsyncWriteExt::write_all(&mut b, b"hello").await.unwrap();

        // Simulasikan liveness-check yang memakan byte pertama…
        let first = first_byte_within(&mut a, Duration::from_secs(5)).await.unwrap();
        assert_eq!(first, b'h');

        // …lalu PrefixedStream mengembalikannya: pembaca tetap melihat "hello".
        let mut wrapped = PrefixedStream::new(a, Some(first));
        let mut buf = [0u8; 5];
        tokio::io::AsyncReadExt::read_exact(&mut wrapped, &mut buf).await.unwrap();
        assert_eq!(&buf, b"hello");

        // Jalur tulis passthrough tetap berfungsi.
        tokio::io::AsyncWriteExt::write_all(&mut wrapped, b"ok").await.unwrap();
        let mut back = [0u8; 2];
        tokio::io::AsyncReadExt::read_exact(&mut b, &mut back).await.unwrap();
        assert_eq!(&back, b"ok");
    }

    /// CX-D04: urutan backoff dial Tor harus 2, 4, 8, 15, 15, … — eksponensial
    /// dengan cap 15 dtk (bukan 30 dtk lama). Mengunci konstanta pacing retry
    /// lewat test supaya perubahan tak sengaja terlihat.
    #[test]
    fn tor_dial_backoff_sequence_caps_at_15s() {
        let mut delay = Duration::from_secs(2);
        let mut seq = vec![delay.as_secs()];
        for _ in 0..4 {
            delay = next_dial_backoff(delay);
            seq.push(delay.as_secs());
        }
        assert_eq!(seq, vec![2, 4, 8, 15, 15]);
    }

    /// CX-AC-02: kanal progress bersifat best-effort — receiver yang di-drop
    /// TIDAK boleh mempengaruhi keberhasilan `establish()`. Dites lewat jalur
    /// LAN dial langsung (tanpa Tor) ke listener lokal.
    #[tokio::test]
    async fn establish_succeeds_with_dropped_progress_receiver() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            // Terima satu koneksi lalu tahan sebentar agar establish selesai.
            let _conn = listener.accept().await;
            tokio::time::sleep(Duration::from_millis(200)).await;
        });

        let (tx, rx) = mpsc::unbounded_channel::<EstablishPhase>();
        drop(rx); // receiver dibuang SEBELUM establish berjalan

        let result = establish(
            "aaaa",
            "bbbb",
            LanMode::Dial(addr),
            None,
            None,
            None,
            Some(tx),
        )
        .await;
        assert!(
            result.is_ok(),
            "establish harus sukses walau receiver progress sudah di-drop"
        );
    }

    /// Koneksi yang langsung ditutup (EOF, bukan diam) harus tetap diserahkan
    /// segera — EOF bukan "silent-hold", handshake di layer atas yang akan
    /// menangani (fail-closed) tanpa perlu menunggu idle_timeout penuh.
    #[tokio::test]
    async fn accept_live_hands_off_immediately_closed_connection() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let idle_timeout = Duration::from_secs(10); // sengaja panjang

        let accept_task =
            tokio::spawn(async move { accept_live_with_timeout(&listener, idle_timeout).await });

        let stream = TcpStream::connect(addr).await.unwrap();
        drop(stream); // tutup langsung tanpa kirim data → EOF di sisi responder

        // Harus selesai JAUH lebih cepat dari idle_timeout (10s) karena EOF
        // terdeteksi via peek(), bukan lewat timeout.
        let result = tokio::time::timeout(Duration::from_secs(2), accept_task)
            .await
            .expect("EOF harus diserahkan segera, bukan menunggu idle_timeout");
        assert!(result.unwrap().is_ok());
    }
}
