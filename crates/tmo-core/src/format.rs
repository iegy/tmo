// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! Byte-level constants of the TMO container (spec §2).

/// File magic: `\x89TMO\r\n\x1a\n`.
pub const MAGIC: [u8; 8] = [0x89, b'T', b'M', b'O', 0x0D, 0x0A, 0x1A, 0x0A];

/// Major version written by this implementation.
pub const VERSION_MAJOR: u16 = 1;
/// Minor version written by this implementation.
pub const VERSION_MINOR: u16 = 0;

/// Major versions this implementation reads. Version 0.1 has the same
/// layout as 1.0 (spec v1.0, Appendix B), so readers take both.
pub const READ_MAJORS: [u16; 2] = [0, 1];

/// Length of the file header.
pub const HEADER_LEN: usize = 20;
/// Offset of the header CRC, which covers every header byte before it.
pub const HEADER_CRC_AT: usize = 16;
/// Length of the trailer at the end of every revision.
pub const TRAILER_LEN: usize = 24;
/// Magic at the end of the trailer.
pub const END_MAGIC: [u8; 8] = *b"TMO_END\0";

/// Magic at the start of a chunk table.
pub const TABLE_MAGIC: [u8; 4] = *b"TBL1";
/// Bytes before the entries: magic, revision, prev_table_offset, entry_count.
pub const TABLE_HEAD_LEN: usize = 20;
/// Bytes after the entries: table_crc.
pub const TABLE_TAIL_LEN: usize = 4;
/// Length of one chunk table entry.
pub const ENTRY_LEN: usize = 40;

/// Default limit on the decoded size of a single chunk (1 GiB, spec §5).
pub const DEFAULT_MAX_CHUNK_LEN: u64 = 1 << 30;

/// Entry flag: the stored bytes are encrypted (spec §7.2).
pub const FLAG_ENCRYPTED: u16 = 0x0001;
/// All entry flags defined by this version.
pub const KNOWN_FLAGS: u16 = FLAG_ENCRYPTED;

/// Total length of a table holding `count` entries, or `None` on overflow.
pub fn table_len(count: u32) -> Option<u64> {
    (count as u64)
        .checked_mul(ENTRY_LEN as u64)?
        .checked_add((TABLE_HEAD_LEN + TABLE_TAIL_LEN) as u64)
}
