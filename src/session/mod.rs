//! Session state machine — "Room" dalam terminologi PRD v0.3.
//!
//! Lifecycle: Connecting → Handshaking → Active → Closed.
//!
//! Saat Closed, `EncryptedSession` (yang membungkus `snow::TransportState`)
//! di-drop; snow menghapus key transport secara internal. Ini SEC-03a:
//! session key tidak bisa dipulihkan setelah room ditutup — ephemeral-by-design,
//! bukan ephemeral-by-policy.

pub(crate) mod file_transfer;

use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use zeroize::{Zeroize, Zeroizing};

use crate::crypto::handshake::HandshakeSession;
use crate::error::Error;
use crate::transport::frame::{flush_writer, read_frame, write_frame, MAX_FRAME_LEN};
use crate::transport::Role;

/// Perintah dari UI ke session task.
pub enum SessionCmd {
    Text(String),
    SendFile {
        header: file_transfer::FileHeader,
        data:   Vec<u8>,
    },
    /// FT-AC-09: penerima menolak file yang SUDAH selesai diterima+diverifikasi
    /// (pilihan [T] di modal). Kirim TYPE_CANCEL agar pengirim tahu file
    /// dibuang, bukan diam-diam tanpa notifikasi ke pihak lain.
    RejectFile,
    /// UX-05: sinkron mode buram ke peer — true = aktif untuk kedua sisi.
    Blur(bool),
}

// FT-01: byte pertama setiap frame post-handshake menentukan tipe konten.
const TYPE_TEXT: u8 = 0x00; // chat plaintext
const TYPE_CAP:  u8 = 0x05; // capability negotiation
const TYPE_BLUR: u8 = 0x06; // UX-05: sinkron mode buram (payload 1 byte on/off)

/// Batas waktu penyelesaian handshake Noise. Mencegah slowloris: peer yang
/// membuka koneksi lalu diam (tidak pernah mengirim message handshake) tidak
/// boleh menahan task + buffer selamanya (DoS-3). Cukup longgar untuk latensi Tor.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(120);

// Versi 3: tambah fitur "blur" (UX-05). Peer lama mengabaikan fitur yang tak
// dikenalnya di array `features` — backward compatible.
const CAP_JSON: &str = r#"{"version":3,"features":["file_transfer","blur"]}"#;

/// State room yang dilaporkan ke UI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionState {
    Connecting,
    Handshaking,
    Active,
    Closed,
}

/// Event dari session task ke UI.
#[derive(Clone, Debug)]
pub enum SessionEvent {
    StateChanged(SessionState),
    /// CX (v0.7): fase pembentukan koneksi dari `transport::establish()`.
    /// Dikirim oleh forwarder di task koneksi TUI — `run_session` tidak pernah
    /// mengirim varian ini (state machine sesi tidak berubah).
    ConnectProgress(crate::transport::EstablishPhase),
    /// M10: transport berhasil tersambung (sebelum handshake). `tor_initiator`
    /// = kita dial via Tor dan sukses → onion service peer reachable →
    /// aplikasi peer PASTI sedang berjalan (presence derivat, tanpa probe).
    /// Dikirim oleh task koneksi TUI, bukan run_session.
    TransportConnected { tor_initiator: bool },
    /// M10: handshake tidak pernah dijawab peer (Error::HandshakeTimeout) —
    /// transport nyambung tapi peer kemungkinan belum membuka room. Dikirim
    /// oleh task koneksi TUI, bukan run_session.
    HandshakeNotAnswered,
    /// Pesan plaintext yang diterima dari peer.
    Message(String),
    /// Peer menutup koneksi (keluar dari room).
    PeerLeft,
    /// Error fatal — koneksi gagal atau handshake gagal.
    Error(String),
    /// FT-01/UX-05: kemampuan peer setelah capability negotiation.
    PeerCapable { file_transfer: bool, blur: bool },
    /// UX-05: peer mengubah mode buram untuk kedua sisi (true = aktif).
    PeerBlur(bool),
    /// FT-01: progress transfer file yang sedang diterima.
    FileProgress { name: String, received: u64, total: u64 },
    /// FT-01: file berhasil diterima dan diverifikasi; data siap disimpan.
    FileReceived { name: String, data: Vec<u8> },
    /// FT-01: transfer gagal (timeout, SHA-256 mismatch, peer cancel).
    /// Selalu berarti transfer yang SEDANG AKTIF di UI (`app.file_transfer`)
    /// gagal — pemanggil boleh reset state ke `None`.
    FileError(String),
    /// FT-AC-11: FileHeader BARU dari peer diabaikan karena satu transfer
    /// sudah aktif di arah manapun. TIDAK mempengaruhi transfer yang sedang
    /// berjalan — UI tidak boleh mereset `app.file_transfer` untuk event ini.
    FileRejectedDuplicate(String),
    /// FT-01: semua chunk file berhasil dikirim ke peer.
    FileSent { name: String },
}

/// Jalankan satu sesi sampai selesai (peer keluar atau UI menutup outgoing).
///
/// - `peer_noise_pk`: untuk initiator WAJIB (static key responder yang dituju).
///   Untuk responder, jika `Some`, dipakai memverifikasi bahwa remote static
///   key cocok dengan kontak yang diharapkan (fail closed bila tidak cocok).
/// - `outgoing`: teks dari UI yang akan dienkripsi dan dikirim.
/// - `events`: kanal event ke UI.
pub async fn run_session<S>(
    stream: S,
    role: Role,
    mut local_noise_sk: [u8; 32],
    peer_noise_pk: Option<[u8; 32]>,
    mut outgoing: UnboundedReceiver<SessionCmd>,
    events: UnboundedSender<SessionEvent>,
) -> Result<(), Error>
where
    S: AsyncRead + AsyncWrite + Unpin + Send,
{
    let _ = events.send(SessionEvent::StateChanged(SessionState::Handshaking));

    // Split lebih dulu supaya jalur read & write independen — bekerja untuk
    // TcpStream (LAN) maupun arti DataStream (Tor) lewat bound generic.
    let (mut rd, wr_raw) = tokio::io::split(stream);
    // BufWriter 128 KB: menggabungkan banyak small writes (2-byte length prefix +
    // payload) menjadi satu operasi besar sebelum dikirim ke jaringan. Kritis
    // untuk Tor — setiap flush memaksa data melewati seluruh 3-hop circuit.
    let mut wr = tokio::io::BufWriter::with_capacity(128 * 1024, wr_raw);

    let mut buf = vec![0u8; MAX_FRAME_LEN + 16];
    let mut scratch = vec![0u8; MAX_FRAME_LEN];

    // --- Handshake Noise_IK (2 message) ---
    let session = match role {
        Role::Initiator => {
            let peer_pk = peer_noise_pk.ok_or(Error::InvalidKey)?;
            let mut hs = HandshakeSession::new_initiator(&local_noise_sk, &peer_pk)?;

            // -> e, es, s, ss
            let n = hs.write_message(&[], &mut scratch)?;
            write_frame(&mut wr, &scratch[..n]).await?;
            flush_writer(&mut wr).await?;

            // <- e, ee, se (dibungkus timeout — cegah slowloris, DoS-3).
            // M10: timeout dipetakan ke HandshakeTimeout (bukan ConnectionClosed
            // generik) — transport tersambung tapi peer tak pernah membalas;
            // UI memakai ini untuk pesan "peer belum membuka room".
            let n = tokio::time::timeout(HANDSHAKE_TIMEOUT, read_frame(&mut rd, &mut buf))
                .await
                .map_err(|_| Error::HandshakeTimeout)??;
            if n == 0 {
                return Err(Error::ConnectionClosed);
            }
            hs.read_message(&buf[..n], &mut scratch)?;

            hs.into_transport()?
        }
        Role::Responder => {
            let mut hs = HandshakeSession::new_responder(&local_noise_sk)?;

            // <- e, es, s, ss (dibungkus timeout — cegah slowloris, DoS-3)
            let n = tokio::time::timeout(HANDSHAKE_TIMEOUT, read_frame(&mut rd, &mut buf))
                .await
                .map_err(|_| Error::HandshakeTimeout)??;
            if n == 0 {
                return Err(Error::ConnectionClosed);
            }
            hs.read_message(&buf[..n], &mut scratch)?;

            // Verifikasi identitas peer bila kontak diketahui (fail closed).
            if let Some(expected) = peer_noise_pk {
                match hs.remote_static() {
                    Some(rs) if rs == expected => {}
                    _ => return Err(Error::IdentityMismatch),
                }
            }

            // -> e, ee, se
            let n = hs.write_message(&[], &mut scratch)?;
            write_frame(&mut wr, &scratch[..n]).await?;
            flush_writer(&mut wr).await?;

            hs.into_transport()?
        }
    };

    // PW-2 (best-effort): salinan noise secret milik task ini tak diperlukan lagi
    // setelah handshake — zeroize. (snow menyimpan salinan internal di luar
    // kendali kita; residual ini diakui.)
    local_noise_sk.zeroize();

    let _ = events.send(SessionEvent::StateChanged(SessionState::Active));

    // --- Active loop ---
    // `session` adalah EncryptedSession; di-drop di akhir fungsi (SEC-03a).
    let mut session = session;

    // FT-01: kirim capability frame segera setelah handshake — tidak menunggu peer.
    {
        let mut cap = Vec::with_capacity(1 + CAP_JSON.len());
        cap.push(TYPE_CAP);
        cap.extend_from_slice(CAP_JSON.as_bytes());
        let padded = crate::crypto::padding::pad(&cap);
        let mut ct = vec![0u8; padded.len() + 16];
        let n = session.encrypt(&padded, &mut ct)?;
        write_frame(&mut wr, &ct[..n]).await?;
        flush_writer(&mut wr).await?;
    }

    let mut ft_rx: Option<file_transfer::FileTransferState> = None;
    let mut ft_deadline: Option<tokio::time::Instant> = None;
    // FT-AC-11: satu transfer aktif per sesi (PRD scope), dua arah sekaligus.
    // `ft_tx_active` menandai kita sedang MENGIRIM; dipakai bersama `ft_rx`
    // untuk menolak FileHeader baru dari peer selama salah satu arah aktif —
    // mencegah FileHeader kedua diam-diam menimpa & meng-zeroize transfer yang
    // sedang berjalan (baik arah masuk maupun keluar).
    let mut ft_tx_active = false;
    // FT-AC-08: batas waktu negosiasi Capability (spec: 5 detik). Bila peer
    // tidak pernah kirim Capability (protokol v1) dalam jendela ini, anggap
    // fallback text-only dan beri tahu UI secara eksplisit — sebelumnya
    // `peer_ft_capable` cuma diam di default `false` tanpa notifikasi apa pun
    // ke user selama peer benar-benar tak pernah mengirim frame apapun.
    let mut cap_deadline: Option<tokio::time::Instant> =
        Some(tokio::time::Instant::now() + Duration::from_secs(5));

    'active: loop {
        tokio::select! {
            maybe_cmd = outgoing.recv() => {
                match maybe_cmd {
                    Some(SessionCmd::Text(mut text)) => {
                        // ZERO-3: plaintext pesan di-zeroize setelah dienkripsi.
                        let mut msg = Zeroizing::new(Vec::with_capacity(1 + text.len()));
                        msg.push(TYPE_TEXT);
                        msg.extend_from_slice(text.as_bytes());
                        let padded = Zeroizing::new(crate::crypto::padding::pad(&msg));
                        let mut ct = vec![0u8; padded.len() + 16];
                        let n = session.encrypt(&padded, &mut ct)?;
                        text.zeroize();
                        if write_frame(&mut wr, &ct[..n]).await.is_err()
                            || flush_writer(&mut wr).await.is_err()
                        {
                            break 'active;
                        }
                    }
                    Some(SessionCmd::SendFile { header, mut data }) => {
                        let name = header.name.clone();
                        ft_tx_active = true;

                        // FileHeader frame: 0x01 | JSON
                        let fh_json = match serde_json::to_vec(&header) {
                            Ok(j) => j,
                            Err(_) => {
                                let _ = events.send(SessionEvent::FileError("Gagal encode FileHeader.".into()));
                                continue 'active;
                            }
                        };
                        // ZERO-3: nama/metadata & isi chunk plaintext di-zeroize.
                        let mut fh_frame = Zeroizing::new(Vec::with_capacity(1 + fh_json.len()));
                        fh_frame.push(file_transfer::TYPE_FH);
                        fh_frame.extend_from_slice(&fh_json);
                        {
                            let padded = Zeroizing::new(crate::crypto::padding::pad(&fh_frame));
                            let mut ct = vec![0u8; padded.len() + 16];
                            let n = session.encrypt(&padded, &mut ct)?;
                            if write_frame(&mut wr, &ct[..n]).await.is_err() {
                                data.zeroize();
                                break 'active;
                            }
                        }

                        // Chunk frames: 0x02 | [idx_u32_BE] | chunk_data
                        // Flush setiap N chunk (~960KB batch) alih-alih setiap
                        // chunk — menghindari 171 flush terpisah melalui Tor
                        // circuit untuk file 10MB.
                        const FLUSH_EVERY_N_CHUNKS: usize = 16;
                        for (i, chunk) in data.chunks(file_transfer::CHUNK_SIZE).enumerate() {
                            let mut cf = Zeroizing::new(Vec::with_capacity(5 + chunk.len()));
                            cf.push(file_transfer::TYPE_CHUNK);
                            cf.extend_from_slice(&(i as u32).to_be_bytes());
                            cf.extend_from_slice(chunk);
                            let padded = Zeroizing::new(crate::crypto::padding::pad(&cf));
                            let mut ct = vec![0u8; padded.len() + 16];
                            let n = session.encrypt(&padded, &mut ct)?;
                            if write_frame(&mut wr, &ct[..n]).await.is_err() {
                                data.zeroize();
                                break 'active;
                            }
                            // Flush berkala: setiap N chunk, kirimkan batch ke jaringan.
                            if (i + 1) % FLUSH_EVERY_N_CHUNKS == 0 && flush_writer(&mut wr).await.is_err() {
                                data.zeroize();
                                break 'active;
                            }
                            // Yield ke tokio scheduler agar select! bisa proses
                            // pesan masuk — mencegah UI freeze selama file transfer.
                            tokio::task::yield_now().await;
                        }

                        // FileEnd frame: 0x03 (marker, bukan rahasia)
                        let end = [file_transfer::TYPE_END];
                        let padded = crate::crypto::padding::pad(&end);
                        let mut ct = vec![0u8; padded.len() + 16];
                        let n = session.encrypt(&padded, &mut ct)?;
                        data.zeroize(); // isi file plaintext dibersihkan setelah terkirim
                        if write_frame(&mut wr, &ct[..n]).await.is_err() {
                            break 'active;
                        }
                        // Flush final: pastikan semua chunk + FileEnd terkirim.
                        let _ = flush_writer(&mut wr).await;

                        ft_tx_active = false;
                        let _ = events.send(SessionEvent::FileSent { name });
                    }
                    Some(SessionCmd::Blur(on)) => {
                        // UX-05: frame kecil non-rahasia — pola sama dengan RejectFile.
                        let frame = [TYPE_BLUR, u8::from(on)];
                        let padded = crate::crypto::padding::pad(&frame);
                        let mut ct = vec![0u8; padded.len() + 16];
                        if let Ok(n) = session.encrypt(&padded, &mut ct) {
                            if write_frame(&mut wr, &ct[..n]).await.is_err()
                                || flush_writer(&mut wr).await.is_err()
                            {
                                break 'active;
                            }
                        }
                    }
                    Some(SessionCmd::RejectFile) => {
                        // FT-AC-09: file sudah selesai diterima+diverifikasi saat
                        // user menekan [T]; beri tahu pengirim lewat frame yang
                        // sama dipakai untuk pembatalan (aman karena FT-AC-11
                        // menjamin cuma ada satu transfer aktif per sesi — tidak
                        // ada transfer lain yang bisa ikut ter-cancel keliru).
                        let cancel = [file_transfer::TYPE_CANCEL];
                        let padded = crate::crypto::padding::pad(&cancel);
                        let mut ct = vec![0u8; padded.len() + 16];
                        if let Ok(n) = session.encrypt(&padded, &mut ct) {
                            let _ = write_frame(&mut wr, &ct[..n]).await;
                            let _ = flush_writer(&mut wr).await;
                        }
                    }
                    None => {
                        // FT-AC-04: room ditutup lokal (UI drop sender). Bila ada
                        // transfer aktif di arah manapun, beri tahu peer secara
                        // eksplisit via TYPE_CANCEL — sebelumnya peer hanya dapat
                        // sinyal generik PeerLeft dari TCP close, tanpa tahu itu
                        // spesifik pembatalan transfer. Best-effort dengan timeout
                        // singkat: tidak boleh menahan task selamanya bila socket
                        // macet (mis. peer berhenti membaca).
                        if ft_rx.is_some() || ft_tx_active {
                            let cancel = [file_transfer::TYPE_CANCEL];
                            let padded = crate::crypto::padding::pad(&cancel);
                            let mut ct = vec![0u8; padded.len() + 16];
                            if let Ok(n) = session.encrypt(&padded, &mut ct) {
                                let _ = tokio::time::timeout(
                                    Duration::from_secs(2),
                                    async {
                                        write_frame(&mut wr, &ct[..n]).await?;
                                        flush_writer(&mut wr).await
                                    },
                                ).await;
                            }
                        }
                        break 'active; // UI menutup room
                    }
                }
            }
            res = read_frame(&mut rd, &mut buf) => {
                let n = match res {
                    Ok(n) => n,
                    Err(_) => break 'active,
                };
                if n == 0 {
                    let _ = events.send(SessionEvent::PeerLeft);
                    break 'active;
                }
                // ZERO-3: plaintext hasil dekripsi (semua pesan/chunk lewat sini)
                // di-zeroize saat drop di akhir iterasi.
                let mut pt = Zeroizing::new(vec![0u8; n]);
                match session.decrypt(&buf[..n], &mut pt) {
                    Ok(m) => {
                        match crate::crypto::padding::unpad(&pt[..m]) {
                            Ok(data) => {
                                if data.is_empty() { break 'active; }
                                match data[0] {
                                    TYPE_TEXT => {
                                        let text = String::from_utf8_lossy(&data[1..]).to_string();
                                        let _ = events.send(SessionEvent::Message(text));
                                    }
                                    TYPE_CAP => {
                                        // FT-AC-08: Capability nyata diterima — timer negosiasi
                                        // tak lagi relevan (baik peer capable maupun tidak,
                                        // hasilnya sudah pasti dari frame ini, bukan tebakan timeout).
                                        cap_deadline = None;
                                        let (ft, blur) = serde_json::from_slice::<serde_json::Value>(&data[1..])
                                            .ok()
                                            .and_then(|v| {
                                                v["features"].as_array().map(|arr| {
                                                    (
                                                        arr.iter().any(|f| f.as_str() == Some("file_transfer")),
                                                        arr.iter().any(|f| f.as_str() == Some("blur")),
                                                    )
                                                })
                                            })
                                            .unwrap_or((false, false));
                                        let _ = events.send(SessionEvent::PeerCapable { file_transfer: ft, blur });
                                    }
                                    TYPE_BLUR => {
                                        // UX-05: peer mengubah mode buram untuk kedua sisi.
                                        if data.len() >= 2 {
                                            let _ = events.send(SessionEvent::PeerBlur(data[1] == 0x01));
                                        }
                                    }
                                    file_transfer::TYPE_FH => {
                                        if let Ok(header) = serde_json::from_slice::<file_transfer::FileHeader>(&data[1..]) {
                                            // FT-AC-11: tolak FileHeader baru bila satu transfer sudah
                                            // aktif di arah manapun (masuk ATAU keluar) — sebelumnya
                                            // header kedua diam-diam menimpa `ft_rx`, men-drop (dan
                                            // meng-zeroize via Drop) transfer yang sedang berjalan
                                            // tanpa notifikasi apa pun ke siapa pun.
                                            if ft_rx.is_some() || ft_tx_active {
                                                let _ = events.send(SessionEvent::FileRejectedDuplicate(
                                                    "Peer mencoba kirim file baru saat satu transfer masih berlangsung — diabaikan.".into(),
                                                ));
                                            } else if let Err(e) = header.validate() {
                                                let _ = events.send(SessionEvent::FileError(e));
                                            } else {
                                                // Clamp deadline agar total_bytes besar tak menonaktifkan timeout (DoS-3).
                                                let secs = 30u64
                                                    .saturating_add(header.total_bytes.div_ceil(10_240))
                                                    .min(file_transfer::MAX_FT_DEADLINE_SECS);
                                                ft_deadline = Some(tokio::time::Instant::now() + Duration::from_secs(secs));
                                                let _ = events.send(SessionEvent::FileProgress {
                                                    name: header.name.clone(),
                                                    received: 0,
                                                    total: header.total_bytes,
                                                });
                                                ft_rx = Some(file_transfer::FileTransferState::new(header));
                                            }
                                        }
                                    }
                                    file_transfer::TYPE_CHUNK => {
                                        if data.len() >= 5 {
                                            if let Some(state) = &mut ft_rx {
                                                let idx = u32::from_be_bytes([data[1], data[2], data[3], data[4]]);
                                                let chunk = data[5..].to_vec();
                                                let received = ((idx as u64 + 1) * file_transfer::CHUNK_SIZE as u64)
                                                    .min(state.header.total_bytes);
                                                let name = state.header.name.clone();
                                                let total = state.header.total_bytes;
                                                state.receive_chunk(idx, chunk);
                                                let _ = events.send(SessionEvent::FileProgress { name, received, total });
                                            }
                                        }
                                    }
                                    file_transfer::TYPE_END => {
                                        if let Some(state) = ft_rx.take() {
                                            ft_deadline = None;
                                            let name = state.header.name.clone();
                                            match state.verify_and_finalize() {
                                                Ok(file_data) => {
                                                    let _ = events.send(SessionEvent::FileReceived { name, data: file_data });
                                                }
                                                Err(e) => {
                                                    let _ = events.send(SessionEvent::FileError(e));
                                                }
                                            }
                                        }
                                    }
                                    file_transfer::TYPE_CANCEL => {
                                        ft_rx = None;
                                        ft_deadline = None;
                                        let _ = events.send(SessionEvent::FileError("Peer membatalkan transfer.".into()));
                                    }
                                    _ => {} // tipe tidak dikenal — abaikan (forward compat)
                                }
                            }
                            Err(()) => break 'active, // padding invalid → fail closed
                        }
                    }
                    Err(_) => break 'active, // dekripsi gagal → fail closed
                }
            }
            _ = async {
                match ft_deadline {
                    Some(d) => tokio::time::sleep_until(d).await,
                    None => std::future::pending::<()>().await,
                }
            } => {
                ft_rx = None;
                ft_deadline = None;
                let _ = events.send(SessionEvent::FileError("Transfer melewati batas waktu.".into()));
            }
            _ = async {
                match cap_deadline {
                    Some(d) => tokio::time::sleep_until(d).await,
                    None => std::future::pending::<()>().await,
                }
            } => {
                // FT-AC-08: 5 detik lewat tanpa Capability dari peer — anggap
                // protokol v1 (fallback text-only) dan beri tahu UI eksplisit.
                cap_deadline = None;
                let _ = events.send(SessionEvent::PeerCapable { file_transfer: false, blur: false });
            }
        }
    }

    let _ = events.send(SessionEvent::StateChanged(SessionState::Closed));
    Ok(())
    // `session` drop di sini → snow menghapus transport key.
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::keypair::NoiseKey;
    use tokio::net::{TcpListener, TcpStream};
    use tokio::sync::mpsc;

    async fn wait_for_message(rx: &mut mpsc::UnboundedReceiver<SessionEvent>) -> String {
        loop {
            match rx.recv().await {
                Some(SessionEvent::Message(m)) => return m,
                Some(_) => continue,
                None => panic!("kanal tertutup sebelum pesan diterima"),
            }
        }
    }

    /// Integration test: dua sesi nyata di atas TCP loopback, handshake penuh,
    /// pesan bolak-balik terenkripsi. Membuktikan frame + crypto + session
    /// bekerja end-to-end tanpa TUI/mDNS.
    #[tokio::test]
    async fn lan_session_message_roundtrip() {
        let server = NoiseKey::generate();
        let client = NoiseKey::generate();
        let server_sk = server.secret_bytes();
        let server_pk = server.public_bytes();
        let client_sk = client.secret_bytes();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        // Responder
        let (resp_out_tx, resp_out_rx) = mpsc::unbounded_channel::<SessionCmd>();
        let (resp_ev_tx, mut resp_ev_rx) = mpsc::unbounded_channel::<SessionEvent>();
        let resp = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            run_session(
                stream,
                Role::Responder,
                server_sk,
                None,
                resp_out_rx,
                resp_ev_tx,
            )
            .await
        });

        // Initiator
        let (init_out_tx, init_out_rx) = mpsc::unbounded_channel::<SessionCmd>();
        let (init_ev_tx, mut init_ev_rx) = mpsc::unbounded_channel::<SessionEvent>();
        let init = tokio::spawn(async move {
            let stream = TcpStream::connect(addr).await.unwrap();
            run_session(
                stream,
                Role::Initiator,
                client_sk,
                Some(server_pk),
                init_out_rx,
                init_ev_tx,
            )
            .await
        });

        // Initiator → Responder
        init_out_tx.send(SessionCmd::Text("halo dari client".to_string())).unwrap();
        assert_eq!(wait_for_message(&mut resp_ev_rx).await, "halo dari client");

        // Responder → Initiator
        resp_out_tx.send(SessionCmd::Text("balasan server".to_string())).unwrap();
        assert_eq!(wait_for_message(&mut init_ev_rx).await, "balasan server");

        // Tutup kedua sisi
        drop(init_out_tx);
        drop(resp_out_tx);
        let _ = resp.await;
        let _ = init.await;
    }

    /// UX-05: capability v3 mengumumkan fitur blur, dan frame TYPE_BLUR
    /// bolak-balik lewat jalur jaringan asli (encrypt/pad/frame) —
    /// SessionCmd::Blur di satu sisi muncul sebagai SessionEvent::PeerBlur
    /// di sisi lain.
    #[tokio::test]
    async fn blur_sync_roundtrip_and_capability() {
        let server = NoiseKey::generate();
        let client = NoiseKey::generate();
        let server_sk = server.secret_bytes();
        let server_pk = server.public_bytes();
        let client_sk = client.secret_bytes();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let (resp_out_tx, resp_out_rx) = mpsc::unbounded_channel::<SessionCmd>();
        let (resp_ev_tx, mut resp_ev_rx) = mpsc::unbounded_channel::<SessionEvent>();
        let resp = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            run_session(stream, Role::Responder, server_sk, None, resp_out_rx, resp_ev_tx).await
        });

        let (init_out_tx, init_out_rx) = mpsc::unbounded_channel::<SessionCmd>();
        let (init_ev_tx, _init_ev_rx) = mpsc::unbounded_channel::<SessionEvent>();
        let init = tokio::spawn(async move {
            let stream = TcpStream::connect(addr).await.unwrap();
            run_session(stream, Role::Initiator, client_sk, Some(server_pk), init_out_rx, init_ev_tx).await
        });

        // Responder harus melihat capability v3 dengan blur = true.
        loop {
            match resp_ev_rx.recv().await {
                Some(SessionEvent::PeerCapable { file_transfer, blur }) => {
                    assert!(file_transfer && blur, "capability v3 harus mengumumkan keduanya");
                    break;
                }
                Some(_) => continue,
                None => panic!("kanal tertutup sebelum PeerCapable"),
            }
        }

        // Initiator aktifkan buram berdua → responder terima PeerBlur(true).
        init_out_tx.send(SessionCmd::Blur(true)).unwrap();
        loop {
            match resp_ev_rx.recv().await {
                Some(SessionEvent::PeerBlur(on)) => { assert!(on); break; }
                Some(_) => continue,
                None => panic!("kanal tertutup sebelum PeerBlur(true)"),
            }
        }

        // Matikan → PeerBlur(false).
        init_out_tx.send(SessionCmd::Blur(false)).unwrap();
        loop {
            match resp_ev_rx.recv().await {
                Some(SessionEvent::PeerBlur(on)) => { assert!(!on); break; }
                Some(_) => continue,
                None => panic!("kanal tertutup sebelum PeerBlur(false)"),
            }
        }

        drop(init_out_tx);
        drop(resp_out_tx);
        let _ = resp.await;
        let _ = init.await;
    }

    /// Responder menolak handshake bila remote static key tidak cocok dengan
    /// kontak yang diharapkan (fail closed — SEC, mencegah impersonation).
    #[tokio::test]
    async fn responder_rejects_unknown_peer() {
        let server = NoiseKey::generate();
        let client = NoiseKey::generate();
        let wrong = NoiseKey::generate(); // identitas yang TIDAK diharapkan

        let server_sk = server.secret_bytes();
        let server_pk = server.public_bytes();
        let client_sk = client.secret_bytes();
        let wrong_pk = wrong.public_bytes();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let (_resp_out_tx, resp_out_rx) = mpsc::unbounded_channel::<SessionCmd>();
        let (resp_ev_tx, _resp_ev_rx) = mpsc::unbounded_channel::<SessionEvent>();
        let resp = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            // Responder mengharapkan `wrong_pk`, tapi client memakai `client_sk`.
            run_session(
                stream,
                Role::Responder,
                server_sk,
                Some(wrong_pk),
                resp_out_rx,
                resp_ev_tx,
            )
            .await
        });

        let (_init_out_tx, init_out_rx) = mpsc::unbounded_channel::<SessionCmd>();
        let (init_ev_tx, _init_ev_rx) = mpsc::unbounded_channel::<SessionEvent>();
        let init = tokio::spawn(async move {
            let stream = TcpStream::connect(addr).await.unwrap();
            run_session(
                stream,
                Role::Initiator,
                client_sk,
                Some(server_pk),
                init_out_rx,
                init_ev_tx,
            )
            .await
        });

        let resp_result = resp.await.unwrap();
        assert!(
            matches!(resp_result, Err(Error::IdentityMismatch)),
            "responder harus menolak peer yang tidak dikenal"
        );
        let _ = init.await;
    }

    // --- TEMP VERIFICATION TEST (FT-AC-01 end-to-end) — dihapus setelah verifikasi ---
    #[tokio::test]
    async fn temp_file_transfer_end_to_end_byte_identical() {
        use sha2::{Digest, Sha256};

        let server = NoiseKey::generate();
        let client = NoiseKey::generate();
        let server_sk = server.secret_bytes();
        let server_pk = server.public_bytes();
        let client_sk = client.secret_bytes();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let (_resp_out_tx, resp_out_rx) = mpsc::unbounded_channel::<SessionCmd>();
        let (resp_ev_tx, mut resp_ev_rx) = mpsc::unbounded_channel::<SessionEvent>();
        let resp = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            run_session(stream, Role::Responder, server_sk, None, resp_out_rx, resp_ev_tx).await
        });

        let (init_out_tx, init_out_rx) = mpsc::unbounded_channel::<SessionCmd>();
        let (init_ev_tx, _init_ev_rx) = mpsc::unbounded_channel::<SessionEvent>();
        let init = tokio::spawn(async move {
            let stream = TcpStream::connect(addr).await.unwrap();
            run_session(stream, Role::Initiator, client_sk, Some(server_pk), init_out_rx, init_ev_tx).await
        });

        // File ~200KB → beberapa chunk @ 60KB, membuktikan chunking+reassembly
        // lewat jalur jaringan asli (encrypt/decrypt/padding/frame), bukan cuma
        // pemanggilan fungsi langsung.
        let total = file_transfer::CHUNK_SIZE * 3 + 777;
        let original: Vec<u8> = (0..total).map(|i| ((i * 7 + 3) % 256) as u8).collect();
        let sha256 = hex::encode(Sha256::digest(&original));
        let chunk_count = (total as u64).div_ceil(file_transfer::CHUNK_SIZE as u64) as u32;
        let header = file_transfer::FileHeader {
            name: "e2e.bin".into(),
            mime: "application/octet-stream".into(),
            total_bytes: total as u64,
            chunk_count,
            sha256,
        };

        init_out_tx
            .send(SessionCmd::SendFile { header, data: original.clone() })
            .unwrap();

        let received = loop {
            match resp_ev_rx.recv().await {
                Some(SessionEvent::FileReceived { data, .. }) => break data,
                Some(SessionEvent::FileError(e)) => panic!("transfer gagal tak terduga: {e}"),
                Some(_) => continue,
                None => panic!("kanal tertutup sebelum FileReceived"),
            }
        };

        assert_eq!(received.len(), original.len());
        assert_eq!(received, original, "file diterima harus byte-identical dgn yang dikirim");

        drop(init_out_tx);
        let _ = resp.await;
        let _ = init.await;
    }

    /// FT-AC-04: bila room ditutup lokal (UI drop pengirim command) selagi
    /// satu transfer masih aktif, peer harus dapat TYPE_CANCEL eksplisit —
    /// bukan cuma sinyal generik PeerLeft dari TCP close. Sisi "initiator" di
    /// test ini dikendalikan manual (bukan run_session) supaya tidak ada frame
    /// susulan yang membuat race dengan penutupan channel di sisi responder.
    #[tokio::test]
    async fn leave_room_mid_receive_sends_explicit_cancel_to_peer() {
        use crate::crypto::handshake::HandshakeSession;
        use crate::identity::keypair::NoiseKey;

        const HS_BUF: usize = 65535;

        let server = NoiseKey::generate();
        let client = NoiseKey::generate();
        let server_sk = server.secret_bytes();
        let server_pk = server.public_bytes();
        let client_sk = client.secret_bytes();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        // Responder = sisi yang diuji, jalankan run_session sungguhan.
        let (resp_out_tx, resp_out_rx) = mpsc::unbounded_channel::<SessionCmd>();
        let (resp_ev_tx, mut resp_ev_rx) = mpsc::unbounded_channel::<SessionEvent>();
        let resp = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            run_session(stream, Role::Responder, server_sk, None, resp_out_rx, resp_ev_tx).await
        });

        // "Initiator" palsu: handshake manual, lalu kirim FileHeader yang
        // menjanjikan banyak chunk tapi TIDAK PERNAH mengirim chunk apa pun —
        // membuat ft_rx responder tetap Some tanpa frame susulan yang bisa balapan
        // dengan deteksi channel tertutup.
        let mut stream = TcpStream::connect(addr).await.unwrap();
        let mut hs = HandshakeSession::new_initiator(&client_sk, &server_pk).unwrap();
        let mut scratch = vec![0u8; HS_BUF];
        let n = hs.write_message(&[], &mut scratch).unwrap();
        write_frame(&mut stream, &scratch[..n]).await.unwrap();
        tokio::io::AsyncWriteExt::flush(&mut stream).await.unwrap();
        let mut buf = vec![0u8; MAX_FRAME_LEN + 16];
        let n = read_frame(&mut stream, &mut buf).await.unwrap();
        hs.read_message(&buf[..n], &mut scratch).unwrap();
        let mut sess = hs.into_transport().unwrap();

        // Abaikan Capability frame yang dikirim responder segera setelah handshake.
        let n = read_frame(&mut stream, &mut buf).await.unwrap();
        let mut discard = vec![0u8; n];
        sess.decrypt(&buf[..n], &mut discard).unwrap();

        let header = file_transfer::FileHeader {
            name: "stalled.bin".into(),
            mime: "application/octet-stream".into(),
            total_bytes: (file_transfer::CHUNK_SIZE as u64) * 5,
            chunk_count: 5,
            sha256: "0".repeat(64),
        };
        let fh_json = serde_json::to_vec(&header).unwrap();
        let mut fh_frame = Vec::with_capacity(1 + fh_json.len());
        fh_frame.push(file_transfer::TYPE_FH);
        fh_frame.extend_from_slice(&fh_json);
        let padded = crate::crypto::padding::pad(&fh_frame);
        let mut ct = vec![0u8; padded.len() + 16];
        let n = sess.encrypt(&padded, &mut ct).unwrap();
        write_frame(&mut stream, &ct[..n]).await.unwrap();
        tokio::io::AsyncWriteExt::flush(&mut stream).await.unwrap();

        // Tunggu responder proses FileHeader (ft_rx jadi Some).
        loop {
            match resp_ev_rx.recv().await {
                Some(SessionEvent::FileProgress { received: 0, .. }) => break,
                Some(SessionEvent::FileError(e)) => panic!("header ditolak tak terduga: {e}"),
                Some(_) => continue,
                None => panic!("kanal event tertutup sebelum FileProgress"),
            }
        }

        // Simulasikan leave_room(): drop pengirim command responder.
        drop(resp_out_tx);

        // Sisi "initiator" palsu harus menerima TYPE_CANCEL dalam waktu wajar.
        let n = tokio::time::timeout(Duration::from_secs(5), read_frame(&mut stream, &mut buf))
            .await
            .expect("timeout menunggu TYPE_CANCEL dari responder")
            .unwrap();
        let mut pt = vec![0u8; n];
        let m = sess.decrypt(&buf[..n], &mut pt).unwrap();
        let data = crate::crypto::padding::unpad(&pt[..m]).unwrap();
        assert_eq!(
            data[0],
            file_transfer::TYPE_CANCEL,
            "room ditutup lokal mid-transfer harus kirim TYPE_CANCEL eksplisit ke peer"
        );

        let _ = resp.await;
    }
}
