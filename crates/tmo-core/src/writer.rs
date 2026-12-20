// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! Writing TMO containers, including incremental updates (spec §2, §6).

use std::collections::HashSet;

use crate::chunk::{ChunkEntry, ChunkType, Encoding};
use crate::error::{Error, Result};
use crate::format::*;
use crate::reader::{ReadOptions, TmoFile};

/// zstd level used for compressed chunks: a good size/speed balance.
pub const ZSTD_LEVEL: i32 = 9;

/// Compresses with the reference zstd library.
#[cfg(feature = "native-zstd")]
fn compress(data: &[u8]) -> Result<Vec<u8>> {
    Ok(zstd::bulk::compress(data, ZSTD_LEVEL)?)
}

/// Compresses with the pure-Rust encoder (no C toolchain needed).
#[cfg(not(feature = "native-zstd"))]
fn compress(data: &[u8]) -> Result<Vec<u8>> {
    use ruzstd::encoding::{compress_to_vec, CompressionLevel};
    Ok(compress_to_vec(data, CompressionLevel::Fastest))
}

/// Builds a new TMO file, or a new revision appended to an existing one.
///
/// ```
/// use tmo_core::{ChunkType, Encoding, TmoFile, Writer};
///
/// let mut w = Writer::new();
/// w.add_chunk(ChunkType::META, 0, br#"{"title":"Hello"}"#, Encoding::Stored)?;
/// let bytes = w.finish()?;
///
/// let file = TmoFile::parse(bytes)?;
/// assert_eq!(file.read_chunk(ChunkType::META, 0)?, br#"{"title":"Hello"}"#);
/// # Ok::<(), tmo_core::Error>(())
/// ```
pub struct Writer {
    buf: Vec<u8>,
    entries: Vec<ChunkEntry>,
    /// Chunks added in this revision, to reject duplicates.
    added: HashSet<(ChunkType, u32)>,
    /// `(table_offset, revision)` of the revision this one updates.
    base: Option<(u64, u32)>,
}

impl Default for Writer {
    fn default() -> Self {
        Self::new()
    }
}

impl Writer {
    /// Starts a new file.
    pub fn new() -> Self {
        let mut buf = Vec::with_capacity(4096);
        buf.extend_from_slice(&MAGIC);
        buf.extend_from_slice(&VERSION_MAJOR.to_le_bytes());
        buf.extend_from_slice(&VERSION_MINOR.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes()); // flags
        let header_crc = crc32fast::hash(&buf);
        buf.extend_from_slice(&header_crc.to_le_bytes());
        debug_assert_eq!(buf.len(), HEADER_LEN);
        Writer {
            buf,
            entries: Vec::new(),
            added: HashSet::new(),
            base: None,
        }
    }

    /// Starts a new revision on top of an existing file. Earlier bytes are kept
    /// unchanged, so earlier revisions and their signatures stay valid.
    pub fn update(existing: Vec<u8>) -> Result<Self> {
        let opts = ReadOptions {
            allow_unknown_critical: true,
            ..ReadOptions::default()
        };
        let file = TmoFile::parse_with(existing, opts)?;
        let latest = file.latest();
        let base = Some((latest.table_offset, latest.number));
        let entries = latest.entries.clone();
        Ok(Writer {
            buf: file.into_bytes(),
            entries,
            added: HashSet::new(),
            base,
        })
    }

    /// Adds a chunk. In an update, a chunk with the same `(type, id)` from the
    /// previous revision is replaced.
    pub fn add_chunk(
        &mut self,
        ty: ChunkType,
        id: u32,
        data: &[u8],
        encoding: Encoding,
    ) -> Result<()> {
        if !self.added.insert((ty, id)) {
            return Err(Error::DuplicateChunk { ty, id });
        }
        let stored: std::borrow::Cow<[u8]> = match encoding {
            Encoding::Stored => data.into(),
            Encoding::Zstd => compress(data)?.into(),
        };
        let entry = ChunkEntry {
            ty,
            id,
            encoding,
            flags: 0,
            crc: crc32fast::hash(&stored),
            offset: self.buf.len() as u64,
            stored_len: stored.len() as u64,
            raw_len: data.len() as u64,
        };
        self.buf.extend_from_slice(&stored);
        self.entries.retain(|e| (e.ty, e.id) != (ty, id));
        self.entries.push(entry);
        Ok(())
    }

    /// Adds a chunk whose stored bytes are already prepared: encoded with
    /// `encoding` and, if `flags` says so, encrypted. `raw_len` is the
    /// length after decoding. Used to copy chunks between files and by
    /// encryption, which works on stored bytes.
    pub fn add_stored_chunk(
        &mut self,
        ty: ChunkType,
        id: u32,
        stored: &[u8],
        encoding: Encoding,
        flags: u16,
        raw_len: u64,
    ) -> Result<()> {
        if flags & !KNOWN_FLAGS != 0 {
            return Err(Error::BadTable(format!(
                "chunk `{ty}` uses reserved flag bits {flags:#06x}"
            )));
        }
        if !self.added.insert((ty, id)) {
            return Err(Error::DuplicateChunk { ty, id });
        }
        let entry = ChunkEntry {
            ty,
            id,
            encoding,
            flags,
            crc: crc32fast::hash(stored),
            offset: self.buf.len() as u64,
            stored_len: stored.len() as u64,
            raw_len,
        };
        self.buf.extend_from_slice(stored);
        self.entries.retain(|e| (e.ty, e.id) != (ty, id));
        self.entries.push(entry);
        Ok(())
    }

    /// Adds a chunk, compressing it with zstd only if that makes it smaller.
    pub fn add_chunk_auto(&mut self, ty: ChunkType, id: u32, data: &[u8]) -> Result<()> {
        let encoding = if data.len() >= 64 {
            let compressed = compress(data)?;
            if compressed.len() < data.len() {
                Encoding::Zstd
            } else {
                Encoding::Stored
            }
        } else {
            Encoding::Stored
        };
        self.add_chunk(ty, id, data, encoding)
    }

    /// Leaves a chunk out of the new revision. Returns whether it existed.
    pub fn remove_chunk(&mut self, ty: ChunkType, id: u32) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| (e.ty, e.id) != (ty, id));
        self.added.remove(&(ty, id));
        before != self.entries.len()
    }

    /// The latest revision of `file` alone, as a new file with one revision
    /// ("compaction", spec §6). Chunks are copied as stored, so encrypted
    /// ones stay encrypted. Earlier revisions, and with them anything that
    /// was removed or replaced, are gone; so are signatures, which name the
    /// revision they cover.
    pub fn compact(file: &TmoFile) -> Result<Vec<u8>> {
        let mut w = Writer::new();
        for e in file.entries().iter().filter(|e| e.ty != ChunkType::SIGN) {
            w.add_stored_chunk(e.ty, e.id, file.stored(e)?, e.encoding, e.flags, e.raw_len)?;
        }
        w.finish()
    }

    /// Writes the chunk table and trailer and returns the file bytes.
    pub fn finish(mut self) -> Result<Vec<u8>> {
        let count = u32::try_from(self.entries.len())
            .map_err(|_| Error::BadTable("too many chunks".into()))?;
        self.entries.sort_by_key(|e| (e.ty, e.id));
        let (prev_offset, revision) = match self.base {
            Some((offset, number)) => (offset, number + 1),
            None => (0, 1),
        };

        let table_offset = self.buf.len() as u64;
        let mut table = Vec::with_capacity(table_len(count).unwrap_or(0) as usize);
        table.extend_from_slice(&TABLE_MAGIC);
        table.extend_from_slice(&revision.to_le_bytes());
        table.extend_from_slice(&prev_offset.to_le_bytes());
        table.extend_from_slice(&count.to_le_bytes());
        for e in &self.entries {
            e.encode(&mut table);
        }
        let crc = crc32fast::hash(&table);
        table.extend_from_slice(&crc.to_le_bytes());

        self.buf.extend_from_slice(&table);
        self.buf.extend_from_slice(&table_offset.to_le_bytes());
        self.buf
            .extend_from_slice(&(table.len() as u64).to_le_bytes());
        self.buf.extend_from_slice(&END_MAGIC);
        Ok(self.buf)
    }
}
