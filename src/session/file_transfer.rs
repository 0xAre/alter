//! FT-01: buffer penerimaan chunk dan verifikasi integritas SHA-256.
#![allow(dead_code)]

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroize;

/// Ukuran chunk: 60 KB per frame.
/// Batas diturunkan dari 64 KB agar ciphertext (padded + 16 byte AEAD tag) tetap
/// di bawah MAX_FRAME_LEN=65535. Dengan BLOCK=256: pad(7+61440)=61696, +16=61712. ✓
pub(crate) const CHUNK_SIZE: usize = 60 * 1024;

/// Batas keras ukuran file yang diterima. Disamakan dengan `MAX_SEND_BYTES` di
/// sisi kirim (FT-AC-02). WAJIB divalidasi juga di sisi TERIMA sebelum
/// mengalokasikan sumber daya apa pun — jika tidak, peer jahat dapat memicu
/// OOM/panic lewat `total_bytes`/`chunk_count` yang tidak masuk akal (DoS-1/DoS-2).
pub(crate) const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024 * 1024;

/// Batas atas jumlah chunk yang mungkin untuk file valid (ceil(4 GiB / 60 KiB)).
pub(crate) const MAX_CHUNK_COUNT: u32 = MAX_FILE_BYTES.div_ceil(CHUNK_SIZE as u64) as u32;

/// Batas atas keras untuk deadline penerimaan file (24 jam). Mencegah peer
/// menonaktifkan timeout dengan mengirim `total_bytes` sangat besar (DoS-3).
pub(crate) const MAX_FT_DEADLINE_SECS: u64 = 24 * 60 * 60;

// Frame type bytes untuk FT-01 (dipakai di session/mod.rs).
pub(crate) const TYPE_FH:     u8 = 0x01;
pub(crate) const TYPE_CHUNK:  u8 = 0x02;
pub(crate) const TYPE_END:    u8 = 0x03;
pub(crate) const TYPE_CANCEL: u8 = 0x04;

/// Metadata file yang dikirim/diterima via FileHeader frame (0x01).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileHeader {
    pub name:        String,
    pub mime:        String,
    pub total_bytes: u64,
    pub chunk_count: u32,
    pub sha256:      String,
}

impl FileHeader {
    /// Validasi header dari peer yang TIDAK terpercaya sebelum mengalokasikan
    /// buffer/deadline. Menutup DoS-1 (buffering tak terbatas) & DoS-2
    /// (`Vec::with_capacity` overflow/OOM). Fail-closed: header apa pun yang
    /// tidak konsisten ditolak.
    pub fn validate(&self) -> Result<(), String> {
        if self.total_bytes == 0 {
            return Err("File kosong (0 byte) ditolak.".into());
        }
        if self.total_bytes > MAX_FILE_BYTES {
            return Err("File melebihi batas 4 GB.".into());
        }
        // chunk_count WAJIB persis ceil(total_bytes / CHUNK_SIZE) — samakan dgn
        // perhitungan sisi kirim (data.len().div_ceil(CHUNK_SIZE)).
        let expected = self.total_bytes.div_ceil(CHUNK_SIZE as u64);
        if expected > MAX_CHUNK_COUNT as u64 || self.chunk_count as u64 != expected {
            return Err("Metadata file tidak konsisten.".into());
        }
        // SHA-256 hex = tepat 64 karakter heksadesimal.
        if self.sha256.len() != 64 || !self.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Hash file tidak valid.".into());
        }
        Ok(())
    }
}

/// State buffer sisi penerima selama transfer berlangsung.
pub struct FileTransferState {
    pub header: FileHeader,
    chunks:     HashMap<u32, Vec<u8>>,
}

impl FileTransferState {
    pub fn new(header: FileHeader) -> Self {
        Self { header, chunks: HashMap::new() }
    }

    /// Simpan satu chunk. Indeks di luar rentang (`>= chunk_count`) DIABAIKAN —
    /// membatasi jumlah entri HashMap ke `chunk_count` sehingga peer tidak bisa
    /// membanjiri memori dengan indeks unik acak (DoS-1). `insert` men-dedup
    /// indeks duplikat, jadi total byte terbuffer ≤ ~total_bytes.
    pub fn receive_chunk(&mut self, index: u32, mut data: Vec<u8>) {
        if index >= self.header.chunk_count {
            data.zeroize();
            return;
        }
        self.chunks.insert(index, data);
    }

    pub fn is_complete(&self) -> bool {
        self.chunks.len() as u32 == self.header.chunk_count
    }

    /// Reassemble semua chunk berurutan lalu verifikasi SHA-256.
    /// Mengembalikan data lengkap jika cocok, atau error jika tidak.
    pub fn verify_and_finalize(mut self) -> Result<Vec<u8>, String> {
        // Kapasitas di-clamp ke MAX_FILE_BYTES agar `total_bytes` yang tidak
        // masuk akal tidak memicu panic "capacity overflow"/OOM (DoS-2). Header
        // seharusnya sudah divalidasi di sisi terima, ini defense-in-depth.
        let cap = self.header.total_bytes.min(MAX_FILE_BYTES) as usize;
        let mut data = Vec::with_capacity(cap);
        for i in 0..self.header.chunk_count {
            match self.chunks.remove(&i) {
                Some(mut chunk) => {
                    data.extend_from_slice(&chunk);
                    chunk.zeroize(); // ZERO-4: jangan tinggalkan salinan plaintext di heap
                }
                None => {
                    data.zeroize();
                    return Err(format!("Chunk {i} hilang — transfer tidak lengkap."));
                }
            }
        }

        let computed = hex::encode(Sha256::digest(&data));
        if computed != self.header.sha256 {
            data.zeroize();
            return Err("Verifikasi SHA-256 gagal — data korup atau dimanipulasi.".into());
        }

        Ok(data)
    }

    pub fn cancel(&mut self) {
        for chunk in self.chunks.values_mut() {
            chunk.zeroize();
        }
        self.chunks.clear();
    }
}

impl Drop for FileTransferState {
    fn drop(&mut self) {
        self.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hdr(total_bytes: u64, chunk_count: u32) -> FileHeader {
        FileHeader {
            name: "x.bin".into(),
            mime: "application/octet-stream".into(),
            total_bytes,
            chunk_count,
            sha256: "a".repeat(64),
        }
    }

    #[test]
    fn validate_accepts_consistent_header() {
        // 1 byte → 1 chunk
        assert!(hdr(1, 1).validate().is_ok());
        // tepat 1 blok chunk
        assert!(hdr(CHUNK_SIZE as u64, 1).validate().is_ok());
        // 1 byte lebih → 2 chunk
        assert!(hdr(CHUNK_SIZE as u64 + 1, 2).validate().is_ok());
    }

    #[test]
    fn validate_rejects_zero_and_oversize() {
        assert!(hdr(0, 0).validate().is_err());
        assert!(hdr(MAX_FILE_BYTES + 1, MAX_CHUNK_COUNT + 1).validate().is_err());
    }

    #[test]
    fn validate_rejects_inconsistent_chunk_count() {
        // total kecil tapi chunk_count dibohongi besar (vektor DoS-1)
        assert!(hdr(1, u32::MAX).validate().is_err());
        assert!(hdr(CHUNK_SIZE as u64 + 1, 1).validate().is_err());
    }

    #[test]
    fn validate_rejects_bad_sha() {
        let mut h = hdr(1, 1);
        h.sha256 = "xyz".into();
        assert!(h.validate().is_err());
        h.sha256 = "z".repeat(64); // panjang benar, bukan hex
        assert!(h.validate().is_err());
    }

    #[test]
    fn receive_chunk_ignores_out_of_range_index() {
        let mut st = FileTransferState::new(hdr(1, 1));
        st.receive_chunk(5, vec![0u8; 10]); // idx 5 >= chunk_count 1 → diabaikan
        assert!(!st.is_complete());
        st.receive_chunk(0, vec![0u8; 1]);
        assert!(st.is_complete());
    }

    #[test]
    fn verify_finalize_rejects_wrong_hash() {
        let mut st = FileTransferState::new(hdr(3, 1));
        st.receive_chunk(0, vec![1u8, 2, 3]);
        assert!(st.verify_and_finalize().is_err()); // sha256 "aaa..." tak cocok
    }

    /// FT-AC-01: file multi-chunk terkirim/diterima, SHA-256 verified,
    /// konten byte-identical — termasuk chunk yang tiba tidak berurutan
    /// (reassembly harus pakai index, bukan urutan insert).
    #[test]
    fn verify_finalize_roundtrip_byte_identical_multi_chunk() {
        // Bangun file ~250 KB (> 4 chunk @ 60KB) dengan konten acak-terstruktur,
        // supaya benar2 menguji reassembly multi-chunk, bukan cuma 1 chunk.
        let total = CHUNK_SIZE * 4 + 12345;
        let original: Vec<u8> = (0..total).map(|i| (i % 251) as u8).collect();
        let sha256 = hex::encode(Sha256::digest(&original));
        let chunk_count = (total as u64).div_ceil(CHUNK_SIZE as u64) as u32;

        let header = FileHeader {
            name: "roundtrip.bin".into(),
            mime: "application/octet-stream".into(),
            total_bytes: total as u64,
            chunk_count,
            sha256,
        };
        header.validate().expect("header harus valid");

        let mut st = FileTransferState::new(header);
        // Feed chunk dengan urutan SENGAJA dibalik untuk membuktikan reassembly
        // memakai index, bukan urutan insert.
        let chunks: Vec<(u32, Vec<u8>)> = original
            .chunks(CHUNK_SIZE)
            .enumerate()
            .map(|(i, c)| (i as u32, c.to_vec()))
            .collect();
        for (idx, data) in chunks.into_iter().rev() {
            st.receive_chunk(idx, data);
        }
        assert!(st.is_complete());

        let result = st.verify_and_finalize().expect("hash cocok, harus Ok");
        assert_eq!(result.len(), original.len());
        assert_eq!(result, original, "konten hasil reassembly harus byte-identical");
    }
}
