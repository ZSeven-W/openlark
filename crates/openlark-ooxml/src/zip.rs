//! Pure-Rust ZIP archive reader and writer supporting STORE and DEFLATE.
//!
//! Enforces strict bounds against malformed archives and zip bombs:
//! - UTF-8 filename flag (bit 11 = `0x0800`)
//! - CRC-32 verification via `crc32fast`
//! - Bounded entry count (default `<= 10_000`)
//! - Bounded inflated byte limit during DEFLATE decompression
//! - Rejects encrypted entries, multi-disk archives, and ZIP64 archives

use std::collections::HashSet;
use std::io::{Read, Write};

use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;

use crate::{CodecError, Result};

/// Maximum number of ZIP central-directory entries allowed by default.
pub const ZIP_DEFAULT_MAX_ENTRIES: usize = 10_000;

const LOCAL_FILE_HEADER_SIG: u32 = 0x0403_4b50;
const CENTRAL_DIR_HEADER_SIG: u32 = 0x0201_4b50;
const EOCD_SIG: u32 = 0x0605_4b50;
const ZIP64_EOCD_LOCATOR_SIG: u32 = 0x0706_4b50;

const FLAG_ENCRYPTED: u16 = 0x0001;
const FLAG_UTF8: u16 = 0x0800;

/// Compression method used when writing a ZIP archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CompressionMode {
    /// Raw DEFLATE compression (falls back to STORE when compressed output is not smaller).
    #[default]
    Deflate,
    /// Uncompressed STORE mode.
    Store,
}

/// Options for building a ZIP archive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZipCreateOptions {
    pub compression: CompressionMode,
    /// MS-DOS modification time (default `0`).
    pub dos_time: u16,
    /// MS-DOS modification date (default `2026-01-01`).
    pub dos_date: u16,
}

impl Default for ZipCreateOptions {
    fn default() -> Self {
        Self {
            compression: CompressionMode::Deflate,
            dos_time: 0,
            // ((2026 - 1980) << 9) | (1 << 5) | 1
            dos_date: (46 << 9) | (1 << 5) | 1,
        }
    }
}

/// Input entry for [`create_zip`] and [`create_zip_with_options`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipEntryInput {
    pub name: String,
    pub data: Vec<u8>,
}

impl ZipEntryInput {
    pub fn new(name: impl Into<String>, data: impl Into<Vec<u8>>) -> Self {
        Self {
            name: name.into(),
            data: data.into(),
        }
    }
}

/// Parsed central-directory metadata for a ZIP entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipEntry {
    pub name: String,
    pub method: u16,
    pub flags: u16,
    pub crc: u32,
    pub compressed_size: u32,
    pub size: u32,
    pub local_offset: u32,
}

struct PreparedEntry {
    name: String,
    raw_size: u32,
    crc: u32,
    method: u16,
    payload: Vec<u8>,
}

/// Compute standard IEEE 802.3 CRC-32 checksum.
pub fn crc32(data: &[u8]) -> u32 {
    crc32fast::hash(data)
}

/// Compress bytes with raw DEFLATE.
pub fn deflate_raw(data: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(data)
        .map_err(|e| CodecError::Zip(format!("deflate compression failed: {e}")))?;
    encoder
        .finish()
        .map_err(|e| CodecError::Zip(format!("deflate finish failed: {e}")))
}

/// Decompress raw DEFLATE bytes with an explicit upper limit (zip-bomb defense).
pub fn inflate_raw(data: &[u8], limit: usize) -> Result<Vec<u8>> {
    let decoder = DeflateDecoder::new(data);
    let mut bounded = decoder.take(limit as u64 + 1);
    let mut out = Vec::new();
    bounded
        .read_to_end(&mut out)
        .map_err(|e| CodecError::Zip(format!("corrupt deflate data: {e}")))?;
    if out.len() > limit {
        return Err(CodecError::Zip("entry exceeds size limit".to_string()));
    }
    Ok(out)
}

/// Build a ZIP archive using default options (DEFLATE with automatic STORE fallback).
pub fn create_zip(entries: &[ZipEntryInput]) -> Result<Vec<u8>> {
    create_zip_with_options(entries, ZipCreateOptions::default())
}

/// Build a ZIP archive with explicit compression and timestamp options.
pub fn create_zip_with_options(
    entries: &[ZipEntryInput],
    options: ZipCreateOptions,
) -> Result<Vec<u8>> {
    if entries.len() > ZIP_DEFAULT_MAX_ENTRIES {
        return Err(CodecError::Zip("too many zip entries".to_string()));
    }
    let mut prepared = Vec::with_capacity(entries.len());
    let mut seen = HashSet::with_capacity(entries.len());

    for entry in entries {
        if !seen.insert(entry.name.as_str()) {
            return Err(CodecError::Zip(format!("duplicate zip entry {}", entry.name)));
        }
        if entry.data.len() >= u32::MAX as usize {
            return Err(CodecError::Zip("zip64 is not supported".to_string()));
        }
        let raw_size = entry.data.len() as u32;
        let entry_crc = crc32(&entry.data);
        let mut method: u16 = 0;
        let mut payload = Vec::new();

        if options.compression == CompressionMode::Deflate && !entry.data.is_empty() {
            let compressed = deflate_raw(&entry.data)?;
            if compressed.len() < entry.data.len() {
                method = 8;
                payload = compressed;
            }
        }
        if method == 0 {
            payload = entry.data.clone();
        }
        if payload.len() >= u32::MAX as usize {
            return Err(CodecError::Zip("zip64 is not supported".to_string()));
        }
        prepared.push(PreparedEntry {
            name: entry.name.clone(),
            raw_size,
            crc: entry_crc,
            method,
            payload,
        });
    }

    assemble_zip(&prepared, options.dos_time, options.dos_date)
}

fn assemble_zip(entries: &[PreparedEntry], dos_time: u16, dos_date: u16) -> Result<Vec<u8>> {
    let mut locals = Vec::new();
    let mut centrals = Vec::new();
    let mut offset: u64 = 0;

    for entry in entries {
        let name_bytes = entry.name.as_bytes();
        if name_bytes.len() > u16::MAX as usize {
            return Err(CodecError::Zip("zip entry name too long".to_string()));
        }
        let compressed_size = entry.payload.len() as u32;
        if offset >= u32::MAX as u64 {
            return Err(CodecError::Zip("zip64 is not supported".to_string()));
        }
        let local_offset = offset as u32;
        let name_len = name_bytes.len() as u16;

        // Local file header (30 bytes + name + payload)
        locals.extend_from_slice(&LOCAL_FILE_HEADER_SIG.to_le_bytes());
        locals.extend_from_slice(&20u16.to_le_bytes()); // version needed
        locals.extend_from_slice(&FLAG_UTF8.to_le_bytes());
        locals.extend_from_slice(&entry.method.to_le_bytes());
        locals.extend_from_slice(&dos_time.to_le_bytes());
        locals.extend_from_slice(&dos_date.to_le_bytes());
        locals.extend_from_slice(&entry.crc.to_le_bytes());
        locals.extend_from_slice(&compressed_size.to_le_bytes());
        locals.extend_from_slice(&entry.raw_size.to_le_bytes());
        locals.extend_from_slice(&name_len.to_le_bytes());
        locals.extend_from_slice(&0u16.to_le_bytes()); // extra len
        locals.extend_from_slice(name_bytes);
        locals.extend_from_slice(&entry.payload);

        // Central directory header (46 bytes + name)
        centrals.extend_from_slice(&CENTRAL_DIR_HEADER_SIG.to_le_bytes());
        centrals.extend_from_slice(&20u16.to_le_bytes()); // version made by
        centrals.extend_from_slice(&20u16.to_le_bytes()); // version needed
        centrals.extend_from_slice(&FLAG_UTF8.to_le_bytes());
        centrals.extend_from_slice(&entry.method.to_le_bytes());
        centrals.extend_from_slice(&dos_time.to_le_bytes());
        centrals.extend_from_slice(&dos_date.to_le_bytes());
        centrals.extend_from_slice(&entry.crc.to_le_bytes());
        centrals.extend_from_slice(&compressed_size.to_le_bytes());
        centrals.extend_from_slice(&entry.raw_size.to_le_bytes());
        centrals.extend_from_slice(&name_len.to_le_bytes());
        centrals.extend_from_slice(&0u16.to_le_bytes()); // extra len
        centrals.extend_from_slice(&0u16.to_le_bytes()); // comment len
        centrals.extend_from_slice(&0u16.to_le_bytes()); // disk number start
        centrals.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        centrals.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        centrals.extend_from_slice(&local_offset.to_le_bytes());
        centrals.extend_from_slice(name_bytes);

        offset += 30 + name_bytes.len() as u64 + entry.payload.len() as u64;
    }

    if offset >= u32::MAX as u64 || centrals.len() >= u32::MAX as usize {
        return Err(CodecError::Zip("zip64 is not supported".to_string()));
    }

    let cd_size = centrals.len() as u32;
    let cd_offset = offset as u32;
    let count = entries.len() as u16;

    let mut out = Vec::with_capacity(locals.len() + centrals.len() + 22);
    out.extend_from_slice(&locals);
    out.extend_from_slice(&centrals);
    out.extend_from_slice(&EOCD_SIG.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0u16.to_le_bytes()); // cd start disk
    out.extend_from_slice(&count.to_le_bytes()); // entries on disk
    out.extend_from_slice(&count.to_le_bytes()); // total entries
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len
    Ok(out)
}

#[inline]
fn read_u16_le(bytes: &[u8], at: usize) -> Result<u16> {
    let slice = bytes
        .get(at..at + 2)
        .ok_or_else(|| CodecError::Zip("unexpected EOF".to_string()))?;
    Ok(u16::from_le_bytes([slice[0], slice[1]]))
}

#[inline]
fn read_u32_le(bytes: &[u8], at: usize) -> Result<u32> {
    let slice = bytes
        .get(at..at + 4)
        .ok_or_else(|| CodecError::Zip("unexpected EOF".to_string()))?;
    Ok(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

/// Parse the ZIP central directory using the default entry limit (`10_000`).
pub fn list_zip(bytes: &[u8]) -> Result<Vec<ZipEntry>> {
    list_zip_with_limit(bytes, ZIP_DEFAULT_MAX_ENTRIES)
}

/// Parse the ZIP central directory with an explicit maximum entry count.
pub fn list_zip_with_limit(bytes: &[u8], max_entries: usize) -> Result<Vec<ZipEntry>> {
    if max_entries == 0 {
        return Err(CodecError::Zip("invalid entry limit".to_string()));
    }
    if bytes.len() < 22 {
        return Err(CodecError::Zip("end of central directory not found".to_string()));
    }
    let min_end = bytes.len().saturating_sub(22 + 0xffff);
    let mut end_at: Option<usize> = None;
    for i in (min_end..=bytes.len() - 22).rev() {
        if read_u32_le(bytes, i)? == EOCD_SIG {
            let comment_len = read_u16_le(bytes, i + 20)? as usize;
            if i + 22 + comment_len == bytes.len() {
                end_at = Some(i);
                break;
            }
        }
    }
    let end_at = end_at.ok_or_else(|| CodecError::Zip("end of central directory not found".to_string()))?;

    // Reject ZIP64 EOCD locator immediately preceding EOCD.
    if end_at >= 20 && read_u32_le(bytes, end_at - 20)? == ZIP64_EOCD_LOCATOR_SIG {
        return Err(CodecError::Zip("zip64 is not supported".to_string()));
    }

    let disk_no = read_u16_le(bytes, end_at + 4)?;
    let cd_disk = read_u16_le(bytes, end_at + 6)?;
    let disk_entries = read_u16_le(bytes, end_at + 8)?;
    let count = read_u16_le(bytes, end_at + 10)?;
    let cd_size = read_u32_le(bytes, end_at + 12)?;
    let cd_offset = read_u32_le(bytes, end_at + 16)?;

    if disk_no != 0 || cd_disk != 0 || disk_entries != count {
        return Err(CodecError::Zip("multi-disk zip is not supported".to_string()));
    }
    if count == 0xffff || cd_offset == 0xffff_ffff || cd_size == 0xffff_ffff {
        return Err(CodecError::Zip("zip64 is not supported".to_string()));
    }
    if (count as usize) > max_entries {
        return Err(CodecError::Zip("too many zip entries".to_string()));
    }
    let cd_end = (cd_offset as usize)
        .checked_add(cd_size as usize)
        .ok_or_else(|| CodecError::Zip("invalid central directory".to_string()))?;
    if cd_end > end_at {
        return Err(CodecError::Zip("invalid central directory".to_string()));
    }

    let mut entries = Vec::with_capacity(count as usize);
    let mut p = cd_offset as usize;
    for _ in 0..count {
        if p + 46 > end_at || read_u32_le(bytes, p)? != CENTRAL_DIR_HEADER_SIG {
            return Err(CodecError::Zip("invalid central directory entry".to_string()));
        }
        let flags = read_u16_le(bytes, p + 8)?;
        let method = read_u16_le(bytes, p + 10)?;
        let entry_crc = read_u32_le(bytes, p + 16)?;
        let compressed_size = read_u32_le(bytes, p + 20)?;
        let size = read_u32_le(bytes, p + 24)?;
        let name_len = read_u16_le(bytes, p + 28)? as usize;
        let extra_len = read_u16_le(bytes, p + 30)? as usize;
        let comment_len = read_u16_le(bytes, p + 32)? as usize;
        let entry_disk = read_u16_le(bytes, p + 34)?;
        let local_offset = read_u32_le(bytes, p + 42)?;

        if entry_disk != 0 {
            return Err(CodecError::Zip("multi-disk zip is not supported".to_string()));
        }
        if compressed_size == 0xffff_ffff || size == 0xffff_ffff || local_offset == 0xffff_ffff {
            return Err(CodecError::Zip("zip64 is not supported".to_string()));
        }
        let name_start = p + 46;
        let name_end = name_start + name_len;
        if name_end + extra_len + comment_len > end_at {
            return Err(CodecError::Zip("invalid entry name".to_string()));
        }
        let name = String::from_utf8_lossy(&bytes[name_start..name_end]).into_owned();
        if (local_offset as usize) + 30 > bytes.len() {
            return Err(CodecError::Zip("invalid local header offset".to_string()));
        }
        entries.push(ZipEntry {
            name,
            method,
            flags,
            crc: entry_crc,
            compressed_size,
            size,
            local_offset,
        });
        p = name_end + extra_len + comment_len;
    }
    Ok(entries)
}

/// Extract and CRC-check one ZIP entry, bounding the inflated byte count to `limit`.
pub fn read_zip_entry(bytes: &[u8], entry: &ZipEntry, limit: usize) -> Result<Vec<u8>> {
    if entry.flags & FLAG_ENCRYPTED != 0 {
        return Err(CodecError::Zip("encrypted entry is not supported".to_string()));
    }
    if (entry.size as usize) > limit {
        return Err(CodecError::Zip("entry exceeds size limit".to_string()));
    }
    let p = entry.local_offset as usize;
    if p + 30 > bytes.len() || read_u32_le(bytes, p)? != LOCAL_FILE_HEADER_SIG {
        return Err(CodecError::Zip("invalid local header".to_string()));
    }
    let local_flags = read_u16_le(bytes, p + 6)?;
    if local_flags & FLAG_ENCRYPTED != 0 {
        return Err(CodecError::Zip("encrypted entry is not supported".to_string()));
    }
    let name_len = read_u16_le(bytes, p + 26)? as usize;
    let extra_len = read_u16_le(bytes, p + 28)? as usize;
    let start = p + 30 + name_len + extra_len;
    let end = start
        .checked_add(entry.compressed_size as usize)
        .ok_or_else(|| CodecError::Zip("truncated entry".to_string()))?;
    if end > bytes.len() {
        return Err(CodecError::Zip("truncated entry".to_string()));
    }
    let raw = &bytes[start..end];
    let data = match entry.method {
        0 => {
            if raw.len() > limit {
                return Err(CodecError::Zip("entry exceeds size limit".to_string()));
            }
            raw.to_vec()
        }
        8 => inflate_raw(raw, limit)?,
        other => {
            return Err(CodecError::Zip(format!(
                "unsupported compression method {other}"
            )));
        }
    };
    if data.len() != entry.size as usize || crc32(&data) != entry.crc {
        return Err(CodecError::Zip("checksum mismatch".to_string()));
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_deflate_and_store_utf8() {
        let large_text = "OpenLark OOXML ZIP test line.\n".repeat(200);
        let inputs = vec![
            ZipEntryInput::new("word/文档.xml", large_text.as_bytes()),
            ZipEntryInput::new("tiny.txt", b"hi".to_vec()),
            ZipEntryInput::new("empty.txt", Vec::new()),
        ];

        let zip_deflate = create_zip(&inputs).unwrap();
        let entries = list_zip(&zip_deflate).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].name, "word/文档.xml");
        assert_eq!(entries[0].method, 8);
        assert_ne!(entries[0].flags & FLAG_UTF8, 0);
        assert_eq!(entries[1].method, 0); // STORE fallback when not smaller
        assert_eq!(entries[2].method, 0);

        for (i, entry) in entries.iter().enumerate() {
            let data = read_zip_entry(&zip_deflate, entry, 1024 * 1024).unwrap();
            assert_eq!(data, inputs[i].data);
        }

        let zip_store = create_zip_with_options(
            &inputs,
            ZipCreateOptions {
                compression: CompressionMode::Store,
                ..Default::default()
            },
        )
        .unwrap();
        let store_entries = list_zip(&zip_store).unwrap();
        assert!(store_entries.iter().all(|e| e.method == 0));
    }

    #[test]
    fn rejects_corrupt_crc_and_zip_bomb() {
        let big = vec![b'A'; 4096];
        let mut zip = create_zip(&[ZipEntryInput::new("big.txt", big)]).unwrap();
        let entries = list_zip(&zip).unwrap();

        // Inflate limit smaller than entry size
        let err = read_zip_entry(&zip, &entries[0], 1024).unwrap_err();
        assert!(err.to_string().contains("size limit"));

        // Corrupt a byte in compressed payload
        let offset = entries[0].local_offset as usize + 30 + entries[0].name.len() + 2;
        zip[offset] ^= 0xff;
        let err = read_zip_entry(&zip, &entries[0], 8192).unwrap_err();
        assert!(matches!(err, CodecError::Zip(_)));
    }

    #[test]
    fn rejects_encrypted_multidisk_and_zip64() {
        let mut zip = create_zip(&[ZipEntryInput::new("a.txt", b"hello".to_vec())]).unwrap();
        // Set encrypted flag in central directory
        let mut enc_zip = zip.clone();
        let cd_pos = enc_zip.len() - 22 - (46 + 5);
        enc_zip[cd_pos + 8] |= 1;
        let entries = list_zip(&enc_zip).unwrap();
        let err = read_zip_entry(&enc_zip, &entries[0], 1024).unwrap_err();
        assert!(err.to_string().contains("encrypted"));

        // Multi-disk EOCD
        let mut md_zip = zip.clone();
        let eocd = md_zip.len() - 22;
        md_zip[eocd + 4] = 1;
        let err = list_zip(&md_zip).unwrap_err();
        assert!(err.to_string().contains("multi-disk"));

        // ZIP64 count sentinel 0xffff
        let eocd = zip.len() - 22;
        zip[eocd + 8] = 0xff;
        zip[eocd + 9] = 0xff;
        zip[eocd + 10] = 0xff;
        zip[eocd + 11] = 0xff;
        let err = list_zip(&zip).unwrap_err();
        assert!(err.to_string().contains("zip64"));
    }

    #[test]
    fn rejects_entry_limit_and_duplicates() {
        let err = create_zip(&[
            ZipEntryInput::new("a.txt", b"1".to_vec()),
            ZipEntryInput::new("a.txt", b"2".to_vec()),
        ])
        .unwrap_err();
        assert!(err.to_string().contains("duplicate"));

        let zip = create_zip(&[
            ZipEntryInput::new("1.txt", b"1".to_vec()),
            ZipEntryInput::new("2.txt", b"2".to_vec()),
        ])
        .unwrap();
        let err = list_zip_with_limit(&zip, 1).unwrap_err();
        assert!(err.to_string().contains("too many"));
    }
}
