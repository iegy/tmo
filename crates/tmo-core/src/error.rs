// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

use crate::chunk::ChunkType;

/// Everything that can go wrong while reading or writing a TMO file.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not a TMO file (bad magic number)")]
    BadMagic,
    #[error("unsupported TMO version {major}.{minor}")]
    UnsupportedVersion { major: u16, minor: u16 },
    #[error("bad header: {0}")]
    BadHeader(&'static str),
    #[error("file is truncated")]
    Truncated,
    #[error("bad trailer: {0}")]
    BadTrailer(&'static str),
    #[error("bad chunk table: {0}")]
    BadTable(String),
    #[error("CRC mismatch in {0}")]
    CrcMismatch(String),
    #[error("invalid chunk type {0:?} (must be four ASCII letters)")]
    InvalidChunkType([u8; 4]),
    #[error("unknown critical chunk `{0}`: this reader cannot display the document")]
    UnknownCritical(ChunkType),
    #[error("duplicate chunk `{ty}` #{id}")]
    DuplicateChunk { ty: ChunkType, id: u32 },
    #[error("chunk `{ty}` #{id} not found")]
    MissingChunk { ty: ChunkType, id: u32 },
    #[error("unknown chunk encoding {0}")]
    UnknownEncoding(u16),
    #[error("chunk `{ty}` #{id} is encrypted")]
    Encrypted { ty: ChunkType, id: u32 },
    #[error("chunk `{ty}` #{id} is too large ({len} bytes, limit {limit})")]
    TooLarge {
        ty: ChunkType,
        id: u32,
        len: u64,
        limit: u64,
    },
    #[error("chunk `{ty}` #{id} decoded to {actual} bytes, expected {expected}")]
    LengthMismatch {
        ty: ChunkType,
        id: u32,
        expected: u64,
        actual: u64,
    },
    #[error("cannot decompress chunk `{ty}` #{id}: {msg}")]
    Decompress { ty: ChunkType, id: u32, msg: String },
    #[error("invalid document: {0}")]
    InvalidDocument(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, Error>;
