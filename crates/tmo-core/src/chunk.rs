// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! Chunk types and chunk table entries (spec §2.3, §3).

use std::fmt;
use std::str::FromStr;

use crate::error::{Error, Result};
use crate::format::{ENTRY_LEN, FLAG_ENCRYPTED, KNOWN_FLAGS};

/// A four-letter chunk type such as `CONT` or `meta`.
///
/// An uppercase first letter marks a *critical* chunk, a lowercase one an
/// *ancillary* chunk (spec §3).
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ChunkType([u8; 4]);

impl ChunkType {
    pub const MANI: ChunkType = ChunkType(*b"MANI");
    pub const CONT: ChunkType = ChunkType(*b"CONT");
    pub const LAYT: ChunkType = ChunkType(*b"LAYT");
    pub const FONT: ChunkType = ChunkType(*b"FONT");
    pub const IMAG: ChunkType = ChunkType(*b"IMAG");
    pub const META: ChunkType = ChunkType(*b"meta");
    pub const ANNO: ChunkType = ChunkType(*b"anno");
    pub const FORM: ChunkType = ChunkType(*b"form");
    pub const SIGN: ChunkType = ChunkType(*b"sign");
    /// What the attached files are (spec §4.7).
    pub const ATCH: ChunkType = ChunkType(*b"atch");
    /// An attached file's bytes.
    pub const FILE: ChunkType = ChunkType(*b"file");
    /// Encryption parameters and wrapped keys (spec §7.2).
    pub const LOCK: ChunkType = ChunkType(*b"LOCK");

    /// Chunk types defined by the specification.
    pub const KNOWN: [ChunkType; 12] = [
        Self::MANI,
        Self::CONT,
        Self::LAYT,
        Self::FONT,
        Self::IMAG,
        Self::META,
        Self::ANNO,
        Self::FORM,
        Self::SIGN,
        Self::LOCK,
        Self::ATCH,
        Self::FILE,
    ];

    /// Builds a chunk type, checking that it is four ASCII letters.
    pub fn new(bytes: [u8; 4]) -> Result<Self> {
        if bytes.iter().all(u8::is_ascii_alphabetic) {
            Ok(ChunkType(bytes))
        } else {
            Err(Error::InvalidChunkType(bytes))
        }
    }

    pub fn as_bytes(&self) -> [u8; 4] {
        self.0
    }

    pub fn as_str(&self) -> &str {
        // Always valid: `new` only accepts ASCII letters.
        std::str::from_utf8(&self.0).unwrap_or("????")
    }

    /// A reader that does not understand a critical chunk must refuse the file.
    pub fn is_critical(&self) -> bool {
        self.0[0].is_ascii_uppercase()
    }

    /// Whether the specification defines this chunk type.
    pub fn is_known(&self) -> bool {
        Self::KNOWN.contains(self)
    }
}

impl fmt::Display for ChunkType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl fmt::Debug for ChunkType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ChunkType({})", self.as_str())
    }
}

impl FromStr for ChunkType {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        let bytes: [u8; 4] = s
            .as_bytes()
            .try_into()
            .map_err(|_| Error::InvalidChunkType([b'?'; 4]))?;
        ChunkType::new(bytes)
    }
}

/// How the stored bytes of a chunk are encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    /// Stored as is.
    Stored,
    /// Compressed with zstd.
    Zstd,
}

impl Encoding {
    pub fn to_u16(self) -> u16 {
        match self {
            Encoding::Stored => 0,
            Encoding::Zstd => 1,
        }
    }

    pub fn from_u16(v: u16) -> Result<Self> {
        match v {
            0 => Ok(Encoding::Stored),
            1 => Ok(Encoding::Zstd),
            other => Err(Error::UnknownEncoding(other)),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Encoding::Stored => "stored",
            Encoding::Zstd => "zstd",
        }
    }
}

/// One entry of a chunk table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkEntry {
    pub ty: ChunkType,
    pub id: u32,
    pub encoding: Encoding,
    pub flags: u16,
    pub crc: u32,
    pub offset: u64,
    pub stored_len: u64,
    pub raw_len: u64,
}

impl ChunkEntry {
    pub fn is_encrypted(&self) -> bool {
        self.flags & FLAG_ENCRYPTED != 0
    }

    pub(crate) fn encode(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.ty.as_bytes());
        out.extend_from_slice(&self.id.to_le_bytes());
        out.extend_from_slice(&self.encoding.to_u16().to_le_bytes());
        out.extend_from_slice(&self.flags.to_le_bytes());
        out.extend_from_slice(&self.crc.to_le_bytes());
        out.extend_from_slice(&self.offset.to_le_bytes());
        out.extend_from_slice(&self.stored_len.to_le_bytes());
        out.extend_from_slice(&self.raw_len.to_le_bytes());
    }

    pub(crate) fn decode(b: &[u8]) -> Result<Self> {
        debug_assert_eq!(b.len(), ENTRY_LEN);
        let ty = ChunkType::new(b[0..4].try_into().unwrap())?;
        let flags = u16::from_le_bytes(b[10..12].try_into().unwrap());
        if flags & !KNOWN_FLAGS != 0 {
            return Err(Error::BadTable(format!(
                "chunk `{ty}` uses reserved flag bits {flags:#06x}"
            )));
        }
        Ok(ChunkEntry {
            ty,
            id: u32::from_le_bytes(b[4..8].try_into().unwrap()),
            encoding: Encoding::from_u16(u16::from_le_bytes(b[8..10].try_into().unwrap()))?,
            flags,
            crc: u32::from_le_bytes(b[12..16].try_into().unwrap()),
            offset: u64::from_le_bytes(b[16..24].try_into().unwrap()),
            stored_len: u64::from_le_bytes(b[24..32].try_into().unwrap()),
            raw_len: u64::from_le_bytes(b[32..40].try_into().unwrap()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn criticality_follows_first_letter() {
        assert!(ChunkType::CONT.is_critical());
        assert!(!ChunkType::META.is_critical());
        assert!(!ChunkType::SIGN.is_critical());
    }

    #[test]
    fn rejects_non_letters() {
        assert!(ChunkType::new(*b"AB1D").is_err());
        assert!("CONTX".parse::<ChunkType>().is_err());
        assert_eq!("meta".parse::<ChunkType>().unwrap(), ChunkType::META);
    }

    #[test]
    fn entry_roundtrip() {
        let e = ChunkEntry {
            ty: ChunkType::FONT,
            id: 7,
            encoding: Encoding::Zstd,
            flags: 0,
            crc: 0xDEAD_BEEF,
            offset: 16,
            stored_len: 100,
            raw_len: 250,
        };
        let mut buf = Vec::new();
        e.encode(&mut buf);
        assert_eq!(buf.len(), ENTRY_LEN);
        assert_eq!(ChunkEntry::decode(&buf).unwrap(), e);
    }
}
