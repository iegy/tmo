// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! Reading and verifying TMO containers (spec §2, §5, §6).
//!
//! Every offset and length in the file is treated as untrusted and checked
//! against the file size before use.

use std::collections::HashSet;
use std::path::Path;

use crate::chunk::{ChunkEntry, ChunkType, Encoding};
use crate::error::{Error, Result};
use crate::format::*;

/// Limits and policies applied while reading.
#[derive(Clone, Debug)]
pub struct ReadOptions {
    /// Largest decoded chunk size accepted, in bytes.
    pub max_chunk_len: u64,
    /// Accept files with critical chunks this reader does not know.
    /// Only for inspection tools: such documents must not be displayed.
    pub allow_unknown_critical: bool,
}

impl Default for ReadOptions {
    fn default() -> Self {
        ReadOptions {
            max_chunk_len: DEFAULT_MAX_CHUNK_LEN,
            allow_unknown_critical: false,
        }
    }
}

/// One chunk table, i.e. one revision of the document.
#[derive(Clone, Debug)]
pub struct Revision {
    pub number: u32,
    pub table_offset: u64,
    pub table_len: u64,
    pub prev_table_offset: u64,
    /// Entries sorted by `(type, id)`.
    pub entries: Vec<ChunkEntry>,
}

/// A parsed TMO file, holding its bytes in memory.
#[derive(Clone, Debug)]
pub struct TmoFile {
    data: Vec<u8>,
    version: (u16, u16),
    latest: Revision,
    options: ReadOptions,
}

impl TmoFile {
    /// Parses a file with default options.
    pub fn parse(data: Vec<u8>) -> Result<Self> {
        Self::parse_with(data, ReadOptions::default())
    }

    /// Reads and parses a file from disk.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        Self::parse(std::fs::read(path)?)
    }

    /// Parses a file with explicit options.
    pub fn parse_with(data: Vec<u8>, options: ReadOptions) -> Result<Self> {
        if data.len() < HEADER_LEN + TRAILER_LEN {
            return Err(if data.len() >= 8 && data[..8] != MAGIC {
                Error::BadMagic
            } else {
                Error::Truncated
            });
        }
        if data[..8] != MAGIC {
            return Err(Error::BadMagic);
        }
        if crc32fast::hash(&data[..HEADER_CRC_AT]) != read_u32(&data, HEADER_CRC_AT) {
            return Err(Error::CrcMismatch("file header".into()));
        }
        let major = u16::from_le_bytes([data[8], data[9]]);
        let minor = u16::from_le_bytes([data[10], data[11]]);
        if !READ_MAJORS.contains(&major) {
            return Err(Error::UnsupportedVersion { major, minor });
        }
        if read_u32(&data, 12) != 0 {
            return Err(Error::BadHeader("reserved header flags are set"));
        }

        let t = &data[data.len() - TRAILER_LEN..];
        if t[16..24] != END_MAGIC {
            return Err(Error::BadTrailer("missing TMO_END marker"));
        }
        let table_offset = u64::from_le_bytes(t[0..8].try_into().unwrap());
        let table_len = u64::from_le_bytes(t[8..16].try_into().unwrap());
        let trailer_start = (data.len() - TRAILER_LEN) as u64;
        if table_offset.checked_add(table_len) != Some(trailer_start) {
            return Err(Error::BadTrailer(
                "chunk table must end right before the trailer",
            ));
        }

        let latest = parse_table(&data, table_offset, &options)?;
        if latest.table_len != table_len {
            return Err(Error::BadTrailer("table length does not match"));
        }

        Ok(TmoFile {
            data,
            version: (major, minor),
            latest,
            options,
        })
    }

    /// `(major, minor)` version from the header.
    pub fn version(&self) -> (u16, u16) {
        self.version
    }

    /// The latest revision.
    pub fn latest(&self) -> &Revision {
        &self.latest
    }

    /// Entries of the latest revision.
    pub fn entries(&self) -> &[ChunkEntry] {
        &self.latest.entries
    }

    /// The raw file bytes.
    pub fn bytes(&self) -> &[u8] {
        &self.data
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.data
    }

    /// All revisions, newest first, by following `prev_table_offset`.
    pub fn revisions(&self) -> Result<Vec<Revision>> {
        let mut out = vec![self.latest.clone()];
        loop {
            let cur = out.last().unwrap();
            if cur.prev_table_offset == 0 {
                break;
            }
            // Earlier tables must sit earlier in the file: this also rules out loops.
            if cur.prev_table_offset >= cur.table_offset {
                return Err(Error::BadTable(
                    "previous table must come before the current one".into(),
                ));
            }
            let prev = parse_table(&self.data, cur.prev_table_offset, &self.options)?;
            if prev.number.checked_add(1) != Some(cur.number) {
                return Err(Error::BadTable(
                    "revision numbers are not consecutive".into(),
                ));
            }
            out.push(prev);
        }
        if out.last().unwrap().number != 1 {
            return Err(Error::BadTable("first revision must be number 1".into()));
        }
        Ok(out)
    }

    /// Finds an entry of the latest revision.
    pub fn entry(&self, ty: ChunkType, id: u32) -> Option<&ChunkEntry> {
        self.latest
            .entries
            .binary_search_by(|e| (e.ty, e.id).cmp(&(ty, id)))
            .ok()
            .map(|i| &self.latest.entries[i])
    }

    /// Whether the latest revision has this chunk.
    pub fn has(&self, ty: ChunkType, id: u32) -> bool {
        self.entry(ty, id).is_some()
    }

    /// Reads and decodes a chunk of the latest revision.
    pub fn read_chunk(&self, ty: ChunkType, id: u32) -> Result<Vec<u8>> {
        let entry = self.entry(ty, id).ok_or(Error::MissingChunk { ty, id })?;
        self.decode(entry)
    }

    /// Verifies and decodes the chunk an entry points to.
    /// The stored bytes of a chunk (encoded, maybe encrypted), after
    /// checking their CRC.
    pub fn stored(&self, e: &ChunkEntry) -> Result<&[u8]> {
        // Bounds were checked in `parse_table`.
        let start = e.offset as usize;
        let stored = &self.data[start..start + e.stored_len as usize];
        if crc32fast::hash(stored) != e.crc {
            return Err(Error::CrcMismatch(format!("chunk `{}` #{}", e.ty, e.id)));
        }
        Ok(stored)
    }

    /// Decodes stored bytes that are not encrypted (or were decrypted),
    /// bounded by the entry's `raw_len`.
    pub fn decode_stored(stored: &[u8], e: &ChunkEntry) -> Result<Vec<u8>> {
        let raw = match e.encoding {
            Encoding::Stored => stored.to_vec(),
            Encoding::Zstd => decompress_bounded(stored, e)?,
        };
        if raw.len() as u64 != e.raw_len {
            return Err(Error::LengthMismatch {
                ty: e.ty,
                id: e.id,
                expected: e.raw_len,
                actual: raw.len() as u64,
            });
        }
        Ok(raw)
    }

    pub fn decode(&self, e: &ChunkEntry) -> Result<Vec<u8>> {
        // Bounds were checked in `parse_table`.
        let start = e.offset as usize;
        let stored = &self.data[start..start + e.stored_len as usize];
        if crc32fast::hash(stored) != e.crc {
            return Err(Error::CrcMismatch(format!("chunk `{}` #{}", e.ty, e.id)));
        }
        if e.is_encrypted() {
            return Err(Error::Encrypted { ty: e.ty, id: e.id });
        }
        let raw = match e.encoding {
            Encoding::Stored => stored.to_vec(),
            Encoding::Zstd => decompress_bounded(stored, e)?,
        };
        if raw.len() as u64 != e.raw_len {
            return Err(Error::LengthMismatch {
                ty: e.ty,
                id: e.id,
                expected: e.raw_len,
                actual: raw.len() as u64,
            });
        }
        Ok(raw)
    }

    /// Decodes every chunk of every revision, checking all CRCs and lengths.
    /// Encrypted chunks are checked by CRC only.
    pub fn verify_all(&self) -> Result<()> {
        for rev in self.revisions()? {
            for e in &rev.entries {
                match self.decode(e) {
                    Ok(_) | Err(Error::Encrypted { .. }) => {}
                    Err(err) => return Err(err),
                }
            }
        }
        Ok(())
    }
}

/// Decompresses at most `raw_len` bytes (already capped by `max_chunk_len`),
/// so a hostile file cannot make us allocate more than it declares.
fn decompress_bounded(stored: &[u8], e: &ChunkEntry) -> Result<Vec<u8>> {
    use std::io::Read;
    let err = |msg: String| Error::Decompress {
        ty: e.ty,
        id: e.id,
        msg,
    };
    // Pure-Rust decoder: untrusted input never reaches C code. It also caps
    // the window size a frame may ask for.
    let decoder =
        ruzstd::decoding::StreamingDecoder::new(stored).map_err(|x| err(x.to_string()))?;
    let mut out = Vec::with_capacity(e.raw_len.min(1 << 20) as usize);
    // Read one byte more than declared to detect oversized output.
    decoder
        .take(e.raw_len + 1)
        .read_to_end(&mut out)
        .map_err(|x| err(x.to_string()))?;
    Ok(out)
}

fn read_u32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn read_u64(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

/// Parses and validates the chunk table at `offset`.
fn parse_table(data: &[u8], offset: u64, opts: &ReadOptions) -> Result<Revision> {
    let file_len = data.len() as u64;
    let head_end = offset
        .checked_add(TABLE_HEAD_LEN as u64)
        .filter(|&end| offset >= HEADER_LEN as u64 && end <= file_len)
        .ok_or_else(|| Error::BadTable("table offset out of range".into()))?;
    let start = offset as usize;
    let head = &data[start..head_end as usize];
    if head[0..4] != TABLE_MAGIC {
        return Err(Error::BadTable("missing TBL1 marker".into()));
    }
    let number = read_u32(head, 4);
    let prev_table_offset = read_u64(head, 8);
    let count = read_u32(head, 16);

    let table_len = table_len(count)
        .filter(|&len| offset.checked_add(len).is_some_and(|end| end <= file_len))
        .ok_or_else(|| Error::BadTable("table runs past end of file".into()))?;
    let end = start + table_len as usize;
    let body = &data[start..end - TABLE_TAIL_LEN];
    if crc32fast::hash(body) != read_u32(data, end - TABLE_TAIL_LEN) {
        return Err(Error::CrcMismatch(format!(
            "chunk table of revision {number}"
        )));
    }
    if number == 0 {
        return Err(Error::BadTable("revision numbers start at 1".into()));
    }

    let mut entries = Vec::with_capacity(count as usize);
    let mut seen = HashSet::new();
    for i in 0..count as usize {
        let at = start + TABLE_HEAD_LEN + i * ENTRY_LEN;
        let e = ChunkEntry::decode(&data[at..at + ENTRY_LEN])?;

        if !seen.insert((e.ty, e.id)) {
            return Err(Error::DuplicateChunk { ty: e.ty, id: e.id });
        }
        if !opts.allow_unknown_critical && e.ty.is_critical() && !e.ty.is_known() {
            return Err(Error::UnknownCritical(e.ty));
        }
        let data_ok = e.offset >= HEADER_LEN as u64
            && e.offset
                .checked_add(e.stored_len)
                .is_some_and(|x| x <= offset);
        if !data_ok {
            return Err(Error::BadTable(format!(
                "chunk `{}` #{} data lies outside its revision",
                e.ty, e.id
            )));
        }
        if e.raw_len > opts.max_chunk_len || e.stored_len > opts.max_chunk_len {
            return Err(Error::TooLarge {
                ty: e.ty,
                id: e.id,
                len: e.raw_len.max(e.stored_len),
                limit: opts.max_chunk_len,
            });
        }
        if e.encoding == Encoding::Stored && !e.is_encrypted() && e.raw_len != e.stored_len {
            return Err(Error::BadTable(format!(
                "stored chunk `{}` #{} has raw_len != stored_len",
                e.ty, e.id
            )));
        }
        entries.push(e);
    }

    // Chunk data must not overlap.
    let mut by_offset: Vec<&ChunkEntry> = entries.iter().collect();
    by_offset.sort_by_key(|e| e.offset);
    for pair in by_offset.windows(2) {
        if pair[0].offset + pair[0].stored_len > pair[1].offset {
            return Err(Error::BadTable(format!(
                "chunks `{}` #{} and `{}` #{} overlap",
                pair[0].ty, pair[0].id, pair[1].ty, pair[1].id
            )));
        }
    }

    entries.sort_by_key(|e| (e.ty, e.id));
    Ok(Revision {
        number,
        table_offset: offset,
        table_len,
        prev_table_offset,
        entries,
    })
}
