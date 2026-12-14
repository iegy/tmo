// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! The TMO conformance suite.
//!
//! `tmo-conformance generate <dir>` writes the files and `manifest.json`;
//! `tmo-conformance check <dir>` opens every file with the reference
//! reader (the same code as the viewer and the libraries) and compares
//! what happens with what the manifest expects.
//!
//! Most files are built byte by byte with [`Raw`], so each invalid file
//! breaks exactly one rule and is otherwise well formed (CRCs included).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;
use tmo_core::{ChunkType, TmoFile};
use tmo_wasm::{Opened, Typesetter};

// ------------------------------------------------------------ raw writer

const MAGIC: [u8; 8] = *b"\x89TMO\r\n\x1a\n";
const END: [u8; 8] = *b"TMO_END\0";

#[derive(Clone)]
struct Chunk {
    ty: [u8; 4],
    id: u32,
    encoding: u16,
    flags: u16,
    data: Vec<u8>,
    /// Defaults to the data's length.
    raw_len: Option<u64>,
    /// Defaults to the right CRC.
    crc: Option<u32>,
    /// Defaults to where the data is written.
    offset: Option<u64>,
}

fn chunk(ty: &str, id: u32, data: impl Into<Vec<u8>>) -> Chunk {
    Chunk {
        ty: ty.as_bytes().try_into().expect("four letters"),
        id,
        encoding: 0,
        flags: 0,
        data: data.into(),
        raw_len: None,
        crc: None,
        offset: None,
    }
}

fn json_chunk(ty: &str, value: &Value) -> Chunk {
    chunk(ty, 0, serde_json::to_vec(value).unwrap())
}

/// A file written field by field, so tests can break any one of them.
#[derive(Clone)]
struct Raw {
    magic: [u8; 8],
    major: u16,
    minor: u16,
    flags: u32,
    header_crc: Option<u32>,
    chunks: Vec<Chunk>,
    table_magic: [u8; 4],
    revision: u32,
    table_crc: Option<u32>,
    end: [u8; 8],
    /// Added to the trailer's table offset.
    table_shift: i64,
}

impl Raw {
    fn new(chunks: Vec<Chunk>) -> Raw {
        Raw {
            magic: MAGIC,
            major: 0,
            minor: 1,
            flags: 0,
            header_crc: None,
            chunks,
            table_magic: *b"TBL1",
            revision: 1,
            table_crc: None,
            end: END,
            table_shift: 0,
        }
    }

    fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&self.magic);
        out.extend_from_slice(&self.major.to_le_bytes());
        out.extend_from_slice(&self.minor.to_le_bytes());
        out.extend_from_slice(&self.flags.to_le_bytes());
        let crc = self.header_crc.unwrap_or_else(|| crc32fast::hash(&out));
        out.extend_from_slice(&crc.to_le_bytes());
        let mut offsets = Vec::new();
        for c in &self.chunks {
            offsets.push(out.len() as u64);
            out.extend_from_slice(&c.data);
        }
        let table_at = out.len();
        let mut t = Vec::new();
        t.extend_from_slice(&self.table_magic);
        t.extend_from_slice(&self.revision.to_le_bytes());
        t.extend_from_slice(&0u64.to_le_bytes());
        t.extend_from_slice(&(self.chunks.len() as u32).to_le_bytes());
        for (c, at) in self.chunks.iter().zip(offsets) {
            t.extend_from_slice(&c.ty);
            t.extend_from_slice(&c.id.to_le_bytes());
            t.extend_from_slice(&c.encoding.to_le_bytes());
            t.extend_from_slice(&c.flags.to_le_bytes());
            t.extend_from_slice(
                &c.crc
                    .unwrap_or_else(|| crc32fast::hash(&c.data))
                    .to_le_bytes(),
            );
            t.extend_from_slice(&c.offset.unwrap_or(at).to_le_bytes());
            t.extend_from_slice(&(c.data.len() as u64).to_le_bytes());
            t.extend_from_slice(&c.raw_len.unwrap_or(c.data.len() as u64).to_le_bytes());
        }
        let crc = self.table_crc.unwrap_or_else(|| crc32fast::hash(&t));
        t.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&t);
        out.extend_from_slice(&((table_at as i64 + self.table_shift) as u64).to_le_bytes());
        out.extend_from_slice(&(t.len() as u64).to_le_bytes());
        out.extend_from_slice(&self.end);
        out
    }
}

/// The chunks of a file's latest revision, decoded and stored plainly.
fn explode(bytes: &[u8]) -> Vec<Chunk> {
    let file = TmoFile::parse(bytes.to_vec()).unwrap();
    file.entries()
        .iter()
        .map(|e| {
            let mut c = chunk(e.ty.as_str(), e.id, file.decode(e).unwrap());
            c.ty = e.ty.as_str().as_bytes().try_into().unwrap();
            c
        })
        .collect()
}

fn find<'a>(chunks: &'a mut [Chunk], ty: &str) -> &'a mut Chunk {
    chunks.iter_mut().find(|c| c.ty == ty.as_bytes()).unwrap()
}

fn edit_json(chunks: &mut [Chunk], ty: &str, f: impl FnOnce(&mut Value)) {
    let c = find(chunks, ty);
    let mut v: Value = serde_json::from_slice(&c.data).unwrap();
    f(&mut v);
    c.data = serde_json::to_vec(&v).unwrap();
    c.raw_len = None;
    c.crc = None;
}

// ------------------------------------------------------------ the cases

#[derive(Serialize, Deserialize)]
struct Case {
    file: String,
    /// `accept` or `reject`.
    expect: String,
    /// The strength of the rule: `MUST` or `SHOULD`.
    level: String,
    /// The section of the specification.
    section: String,
    description: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    password: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pages: Option<usize>,
    /// The document's text starts with this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    /// The kind of every signature, in order: `valid`,
    /// `modified_after_signing` or `invalid`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    signatures: Option<Vec<String>>,
}

struct Suite {
    cases: Vec<(Case, Vec<u8>)>,
}

impl Suite {
    fn add(
        &mut self,
        name: &str,
        expect: &str,
        level: &str,
        section: &str,
        description: &str,
        bytes: Vec<u8>,
    ) -> &mut Case {
        let dir = if expect == "accept" {
            "valid"
        } else {
            "invalid"
        };
        self.cases.push((
            Case {
                file: format!("{dir}/{name}.tmo"),
                expect: expect.into(),
                level: level.into(),
                section: section.into(),
                description: description.into(),
                password: None,
                pages: None,
                text: None,
                signatures: None,
            },
            bytes,
        ));
        &mut self.cases.last_mut().unwrap().0
    }
    fn accept(
        &mut self,
        name: &str,
        section: &str,
        description: &str,
        bytes: Vec<u8>,
    ) -> &mut Case {
        self.add(name, "accept", "MUST", section, description, bytes)
    }
    fn reject(
        &mut self,
        name: &str,
        section: &str,
        description: &str,
        bytes: Vec<u8>,
    ) -> &mut Case {
        self.add(name, "reject", "MUST", section, description, bytes)
    }
}

const TEXT: &str = "مرحبا بالعالم. Hello, world.";

fn manifest_json(profile: &str, pages: Option<usize>) -> Value {
    let mut m =
        json!({"format": "tmo", "version": "0.1", "lang": "ar", "dir": "rtl", "profile": profile});
    if let Some(p) = pages {
        m["page_count"] = json!(p);
    }
    m
}

fn reflow_chunks() -> Vec<Chunk> {
    vec![
        json_chunk("MANI", &manifest_json("reflow", None)),
        json_chunk(
            "CONT",
            &json!({"blocks": [
                {"id": "b1", "type": "heading", "level": 1, "content": [{"text": "عنوان"}]},
                {"id": "b2", "type": "paragraph", "content": [{"text": TEXT}]}
            ]}),
        ),
    ]
}

/// A 1×1 PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0xDA, 0x63, 0xFC, 0xCF, 0xC0, 0x50,
    0x0F, 0x00, 0x04, 0x85, 0x01, 0x80, 0x84, 0xA9, 0x8C, 0x21, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45,
    0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
];

/// A PNG header claiming `w` × `h` pixels (no image data follows).
fn png_header(w: u32, h: u32) -> Vec<u8> {
    let mut ihdr = b"IHDR".to_vec();
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut out = PNG[..8].to_vec();
    out.extend_from_slice(&13u32.to_be_bytes());
    out.extend_from_slice(&ihdr);
    out.extend_from_slice(&crc32fast::hash(&ihdr).to_be_bytes());
    out.extend_from_slice(&PNG[33..]);
    out
}

fn typeset(markdown: &str, paper: &str, images: &[(&str, &[u8])]) -> Vec<u8> {
    let font = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fonts/NotoNaskhArabic-Regular.ttf"
    ))
    .unwrap();
    let mut t = Typesetter::new(font, None).unwrap();
    for (name, data) in images {
        assert!(t.set_image(name, data.to_vec(), 0));
    }
    t.build(markdown, paper, "auto", "", "").unwrap()
}

/// A fixed, two-page document whose second page is landscape, rebuilt from
/// a typeset one.
fn fixed_chunks() -> Vec<Chunk> {
    let doc = typeset(
        &format!("# عنوان\n\n{TEXT} `.tmo`\n\n![صورة](p.png)\n\n- بند\n"),
        "a5",
        &[("p.png", PNG)],
    );
    explode(&doc)
}

fn generate() -> Suite {
    let mut s = Suite { cases: Vec::new() };
    let reflow = || Raw::new(reflow_chunks());

    // -------------------------------------------------- valid files
    s.accept(
        "reflow-minimal",
        "§3",
        "A reflow-only document: a manifest and content, nothing else.",
        reflow().bytes(),
    )
    .text = Some("عنوان".into());
    s.cases.last_mut().unwrap().0.pages = Some(0);

    let fixed = typeset(
        &format!("# عنوان\n\n{TEXT}\n\n```\ncode\n```\n\n| أ | ب |\n|---|---|\n| 1 | 2 |\n"),
        "a4",
        &[],
    );
    let c = s.accept(
        "fixed-arabic",
        "§4.3",
        "A fixed Arabic document as the reference writer makes it, zstd chunks included.",
        fixed.clone(),
    );
    c.pages = Some(1);
    c.text = Some("عنوان".into());

    let c = s.accept(
        "fixed-stored",
        "§2.3",
        "The same kind of document with every chunk stored (encoding 0).",
        Raw::new(fixed_chunks()).bytes(),
    );
    c.pages = Some(1);
    c.text = Some("عنوان".into());

    let mut chunks = fixed_chunks();
    edit_json(&mut chunks, "LAYT", |l| {
        let page = l["pages"][0].clone();
        let mut wide = page.clone();
        wide["width"] = page["height"].clone();
        wide["height"] = page["width"].clone();
        l["pages"].as_array_mut().unwrap().push(wide);
    });
    edit_json(&mut chunks, "MANI", |m| m["page_count"] = json!(2));
    let c = s.accept(
        "mixed-page-sizes",
        "§4.3",
        "Two pages of different sizes: A5 portrait, then landscape.",
        Raw::new(chunks).bytes(),
    );
    c.pages = Some(2);

    let mut chunks = reflow_chunks();
    chunks.push(chunk("xtra", 0, b"anything".to_vec()));
    s.accept(
        "unknown-ancillary",
        "§3",
        "An ancillary chunk the reader does not know is ignored.",
        Raw::new(chunks).bytes(),
    );

    let mut raw = reflow();
    raw.minor = 9;
    s.add(
        "higher-minor-version",
        "accept",
        "SHOULD",
        "§2.1",
        "Version 0.9: a higher minor version of a supported major version.",
        raw.bytes(),
    );

    let mut chunks = reflow_chunks();
    edit_json(&mut chunks, "MANI", |m| m["version"] = json!("1.0"));
    let mut raw = Raw::new(chunks);
    raw.major = 1;
    raw.minor = 0;
    s.accept(
        "version-1.0",
        "§2.1",
        "Version 1.0, which has the same layout as 0.1.",
        raw.bytes(),
    );

    let mut chunks = reflow_chunks();
    chunks.push(json_chunk(
        "meta",
        &json!({"title": "عنوان", "authors": ["كاتب"], "x-custom": {"kept": true}}),
    ));
    s.accept(
        "meta-unknown-fields",
        "§4.6",
        "Metadata with a field the reader does not know.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = reflow_chunks();
    edit_json(&mut chunks, "CONT", |c| {
        c["blocks"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "b3", "type": "image", "image": 0, "alt": "صورة غير موجودة"}));
    });
    s.accept(
        "image-zero",
        "§4.2",
        "An image block whose picture is not in the file (image 0) shows its alt text.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = reflow_chunks();
    edit_json(&mut chunks, "CONT", |c| {
        c["blocks"].as_array_mut().unwrap().push(json!({"id": "b3", "type": "list", "ordered": true, "items": [
            [{"id": "b4", "type": "paragraph", "content": [{"text": "بند", "marks": ["bold", {"link": "https://example.com"}]}]}]
        ]}));
        c["blocks"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "b5", "type": "quote", "blocks": [
                {"id": "b6", "type": "code", "text": "x = 1", "lang": "python"}
            ]}));
        c["blocks"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "b7", "type": "page_break"}));
    });
    s.accept(
        "nested-blocks",
        "§4.2",
        "Lists, quotes, code, marks and links nested in the content tree.",
        Raw::new(chunks).bytes(),
    );

    // An update: revision 2 replaces the content.
    let mut w = tmo_core::writer::Writer::update(reflow().bytes()).unwrap();
    let cont = json!({"blocks": [{"id": "b1", "type": "paragraph", "content": [{"text": "النسخة الثانية"}]}]});
    w.add_chunk(
        ChunkType::CONT,
        0,
        &serde_json::to_vec(&cont).unwrap(),
        tmo_core::Encoding::Stored,
    )
    .unwrap();
    s.accept(
        "revision-update",
        "§6",
        "Revision 2 replaces the content; the reader shows the latest revision.",
        w.finish().unwrap(),
    )
    .text = Some("النسخة الثانية".into());

    // Signatures, with a fixed key so the files are reproducible.
    let key = tmo_sign::SecretKey::from_text(
        "TMO ed25519 secret key v1\nAAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=\n",
    )
    .unwrap();
    let time = Some("2026-12-13T00:00:00Z");
    let signed = tmo_sign::sign(fixed.clone(), &key, Some("مُختبِر"), time).unwrap();
    s.accept("signed", "§7.1", "One valid signature.", signed.clone())
        .signatures = Some(vec!["valid".into()]);

    let twice = tmo_sign::sign(signed.clone(), &key, Some("ثاني"), time).unwrap();
    s.accept(
        "signed-twice",
        "§7.1",
        "Two signatures, one after the other; both cover the document as it is.",
        twice,
    )
    .signatures = Some(vec!["valid".into(), "valid".into()]);

    let mut w = tmo_core::writer::Writer::update(signed.clone()).unwrap();
    w.add_chunk(
        ChunkType::META,
        0,
        br#"{"title":"changed"}"#,
        tmo_core::Encoding::Stored,
    )
    .unwrap();
    s.accept(
        "signed-then-changed",
        "§7.1",
        "Signed, then changed in a later revision: the signature is valid but reports the change.",
        w.finish().unwrap(),
    )
    .signatures = Some(vec!["modified_after_signing".into()]);

    s.accept(
        "signature-invalid",
        "§7.1",
        "A signature whose bytes were altered: the document opens, the signature is invalid.",
        altered_signature(&signed),
    )
    .signatures = Some(vec!["invalid".into()]);

    // Encryption.
    let locked = tmo_wasm::encrypt(fixed.clone(), "كلمة-سر").unwrap();
    let c = s.accept(
        "encrypted",
        "§7.2",
        "Locked with a password; opened with it.",
        locked.clone(),
    );
    c.password = Some("كلمة-سر".into());
    c.text = Some("عنوان".into());
    let c = s.reject(
        "encrypted-wrong-password",
        "§7.2",
        "Locked with a password; the password given is wrong.",
        locked.clone(),
    );
    c.password = Some("wrong".into());
    s.reject(
        "encrypted-no-password",
        "§7.2",
        "Locked with a password; none given.",
        locked.clone(),
    );
    let c = s.accept(
        "encrypted-signed",
        "§7.2",
        "Encrypted, then signed: the signature is checked without decrypting.",
        tmo_sign::sign(locked.clone(), &key, None, time).unwrap(),
    );
    c.password = Some("كلمة-سر".into());
    c.signatures = Some(vec!["valid".into()]);

    // -------------------------------------------------- invalid: container
    let mut raw = reflow();
    raw.magic[1] = b'X';
    s.reject(
        "bad-magic",
        "§2.1",
        "The magic number is wrong.",
        raw.bytes(),
    );

    let mut raw = reflow();
    raw.header_crc = Some(0x1234_5678);
    s.reject(
        "bad-header-crc",
        "§2.1",
        "header_crc does not match the header.",
        raw.bytes(),
    );

    let mut raw = reflow();
    raw.major = 2;
    s.reject(
        "unsupported-major-version",
        "§2.1",
        "Version 2.1: a major version the reader does not support.",
        raw.bytes(),
    );

    let mut raw = reflow();
    raw.revision = 2;
    s.reject(
        "revision-chain-broken",
        "§2.2",
        "The only table says it is revision 2, with no previous table.",
        raw.bytes(),
    );

    let mut raw = reflow();
    raw.flags = 1;
    s.reject(
        "reserved-header-flags",
        "§2.1",
        "The header sets reserved flag bits.",
        raw.bytes(),
    );

    let mut raw = reflow();
    raw.end = *b"TMO_ENX\0";
    s.reject(
        "bad-end-magic",
        "§2.4",
        "The trailer's end magic is wrong.",
        raw.bytes(),
    );

    let mut raw = reflow();
    raw.table_shift = 1_000_000;
    s.reject(
        "table-offset-outside-file",
        "§5",
        "The trailer points past the end of the file.",
        raw.bytes(),
    );

    let mut raw = reflow();
    raw.table_shift = -4;
    s.reject(
        "table-offset-wrong",
        "§2.4",
        "The trailer points four bytes before the table.",
        raw.bytes(),
    );

    let mut raw = reflow();
    raw.table_magic = *b"TBL2";
    s.reject(
        "bad-table-magic",
        "§2.2",
        "The table magic is wrong.",
        raw.bytes(),
    );

    let mut raw = reflow();
    raw.table_crc = Some(0);
    s.reject(
        "bad-table-crc",
        "§2.2",
        "table_crc does not match the table.",
        raw.bytes(),
    );

    let mut b = reflow().bytes();
    b.truncate(b.len() - 30);
    s.reject("truncated", "§5", "The file is cut short.", b);

    let mut chunks = reflow_chunks();
    chunks[1].crc = Some(0);
    s.reject(
        "bad-chunk-crc",
        "§2.3",
        "A chunk's CRC does not match its stored bytes.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = reflow_chunks();
    chunks[1].raw_len = Some(chunks[1].data.len() as u64 + 1);
    s.reject(
        "raw-len-mismatch",
        "§2.3",
        "A stored chunk whose raw_len differs from its length.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = reflow_chunks();
    chunks[1].offset = Some(1_000_000);
    s.reject(
        "chunk-outside-file",
        "§5",
        "A chunk's offset is past the end of the file.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = reflow_chunks();
    chunks[1].offset = Some(4);
    chunks[1].crc = Some(0);
    s.reject(
        "chunk-in-header",
        "§2.3",
        "A chunk's data overlaps the header.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = reflow_chunks();
    let mut copy = chunks[1].clone();
    copy.ty = *b"meta";
    chunks.push(copy);
    let mut raw = Raw::new(chunks);
    let bytes = raw.bytes();
    // Point the meta entry at the CONT chunk's bytes, overlapping it.
    let cont_at = 20 + raw.chunks[0].data.len() as u64;
    raw.chunks[2].offset = Some(cont_at);
    let _ = bytes;
    s.reject(
        "overlapping-chunks",
        "§2.3",
        "Two entries share the same stored bytes.",
        raw.bytes(),
    );

    let mut chunks = reflow_chunks();
    chunks.push(chunks[1].clone());
    s.reject(
        "duplicate-chunk",
        "§2.3",
        "Two entries with the same (type, id).",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = reflow_chunks();
    chunks[1].flags = 2;
    s.reject(
        "reserved-entry-flag",
        "§2.3",
        "An entry sets a reserved flag bit.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = reflow_chunks();
    chunks[1].encoding = 7;
    s.reject(
        "unknown-encoding",
        "§2.3",
        "An entry uses an encoding that does not exist.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = reflow_chunks();
    chunks.push(chunk("XTRA", 0, b"anything".to_vec()));
    s.reject(
        "unknown-critical",
        "§3",
        "A critical chunk the reader does not know.",
        Raw::new(chunks).bytes(),
    );

    // -------------------------------------------------- invalid: document
    let chunks = vec![reflow_chunks().remove(1)];
    s.reject(
        "missing-manifest",
        "§3",
        "No MANI chunk.",
        Raw::new(chunks).bytes(),
    );

    let chunks = vec![reflow_chunks().remove(0)];
    s.reject(
        "missing-content",
        "§3",
        "No CONT chunk.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = reflow_chunks();
    edit_json(&mut chunks, "MANI", |m| m["format"] = json!("pdf"));
    s.reject(
        "manifest-wrong-format",
        "§4.1",
        "The manifest's format is not \"tmo\".",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = reflow_chunks();
    find(&mut chunks, "CONT").data = b"{\"blocks\": [".to_vec();
    s.reject(
        "content-not-json",
        "§3",
        "The content is not valid JSON.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = reflow_chunks();
    edit_json(&mut chunks, "CONT", |c| c["blocks"][1]["id"] = json!("b1"));
    s.reject(
        "duplicate-block-id",
        "§4.2",
        "Two blocks share an id.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = reflow_chunks();
    edit_json(&mut chunks, "CONT", |c| c["blocks"][1]["id"] = json!(""));
    s.reject(
        "empty-block-id",
        "§4.2",
        "A block with an empty id.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = reflow_chunks();
    edit_json(&mut chunks, "CONT", |c| c["blocks"][0]["level"] = json!(7));
    s.reject(
        "heading-level",
        "§4.2",
        "A heading of level 7.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = reflow_chunks();
    edit_json(&mut chunks, "CONT", |c| {
        c["blocks"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "b3", "type": "image", "image": 5, "alt": "x"}));
    });
    s.reject(
        "image-block-missing-picture",
        "§4.2",
        "An image block names an IMAG chunk the file does not have.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = reflow_chunks();
    edit_json(&mut chunks, "CONT", |c| {
        c["blocks"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "b3", "type": "image", "image": 1}));
    });
    chunks.push(chunk("IMAG", 1, PNG.to_vec()));
    s.reject(
        "image-without-alt",
        "§4.2",
        "An image block without alt text.",
        Raw::new(chunks).bytes(),
    );

    let placed = |extra: serde_json::Value| {
        let mut chunks = reflow_chunks();
        edit_json(&mut chunks, "CONT", |c| {
            let mut b = json!({"id": "b3", "type": "image", "image": 1, "alt": "ختم"});
            for (k, v) in extra.as_object().unwrap() {
                b[k] = v.clone();
            }
            c["blocks"].as_array_mut().unwrap().push(b);
        });
        chunks.push(chunk("IMAG", 1, PNG.to_vec()));
        Raw::new(chunks).bytes()
    };
    s.accept(
        "image-placement",
        "§4.2",
        "A picture turned 15 degrees, behind the text, at a given place.",
        placed(json!({"rotate": 15, "wrap": "behind", "position": [3000, 5000]})),
    );
    s.reject(
        "image-rotate-out-of-range",
        "§4.2",
        "A picture turned 360 degrees (rotate is 0 to 359).",
        placed(json!({"rotate": 360})),
    );
    s.reject(
        "image-wrap-unknown",
        "§4.2",
        "A picture with a wrap this version does not define.",
        placed(json!({"wrap": "left"})),
    );

    let mut chunks = reflow_chunks();
    edit_json(&mut chunks, "CONT", |c| {
        c["blocks"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "b3", "type": "script", "text": "alert(1)"}));
    });
    s.reject(
        "unknown-block-type",
        "§4.2",
        "A block type that 0.1 does not define.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = reflow_chunks();
    edit_json(&mut chunks, "CONT", |c| {
        c["blocks"][1]["content"][0]["marks"] = json!(["blink"])
    });
    s.reject(
        "unknown-mark",
        "§4.2",
        "A mark that 1.0 does not define.",
        Raw::new(chunks).bytes(),
    );

    // Styling (§4.2.1–§4.2.3).
    let styled = || {
        let mut chunks = reflow_chunks();
        edit_json(&mut chunks, "CONT", |c| {
            c["page"] = json!({
                "width": 59528, "height": 84189,
                "margins": {"top": 5000, "bottom": 5000, "start": 4000, "end": 6000},
                "columns": 2, "column_gap": 2000, "numbers": true, "first_number": 3,
                "header": [{"id": "hd", "type": "paragraph", "content": [{"text": "رأس"}]}],
                "footer": [{"id": "ft", "type": "paragraph", "style": {"align": "center"},
                            "content": [{"text": "1", "marks": ["page"]}, {"text": "/"},
                                        {"text": "1", "marks": ["pages"]}]}]
            });
            let blocks = c["blocks"].as_array_mut().unwrap();
            blocks[1]["style"] = json!({
                "align": "justify", "dir": "rtl", "line_height": 150,
                "space_before": 0, "space_after": 600, "indent_start": 1200,
                "indent_end": 0, "first_line": -600, "color": "#1F2328",
                "background": "#E3F2FD", "size": 1300, "font": "Noto Naskh Arabic"
            });
            blocks[1]["content"] = json!([
                {"text": "أحمر ", "marks": [{"color": "#C62828"}, "bold"]},
                {"text": "مظلل ", "marks": [{"highlight": "#FFF59D"}, {"size": 1600}]},
                {"text": "بخط آخر", "marks": [{"font": "Amiri"}, "italic"]}
            ]);
            blocks.push(
                json!({"id": "t", "type": "table", "widths": [1, 2], "header_rows": 1,
                "border": {"width": 30, "color": "#000000"},
                "rows": [
                    [[{"id": "c1", "type": "paragraph", "content": [{"text": "أ"}]}],
                     {"blocks": [{"id": "c2", "type": "paragraph", "content": [{"text": "ب"}]}],
                      "rowspan": 2, "valign": "middle", "background": "#FFE0B2"}],
                    [[{"id": "c3", "type": "paragraph", "content": [{"text": "ج"}]}]],
                    [{"blocks": [{"id": "c4", "type": "paragraph", "content": [{"text": "د"}]}],
                      "colspan": 2}]
                ]}),
            );
            blocks.push(
                json!({"id": "img", "type": "image", "image": 0, "alt": "صورة",
                "caption": [{"text": "شكل ١"}], "style": {"align": "start"}}),
            );
            blocks.push(json!({"id": "br", "type": "page_break",
                "page": {"width": 84189, "height": 59528, "columns": 1}}));
        });
        chunks
    };
    s.accept(
        "styled-content",
        "§4.2.1",
        "Every block style, styled marks, a table with spans, a caption and page setups.",
        Raw::new(styled()).bytes(),
    );
    type Breaker = (&'static str, &'static str, &'static str, fn(&mut Value));
    let bad: [Breaker; 7] = [
        (
            "bad-mark-color",
            "§4.2",
            "A color mark that is not #RRGGBB.",
            |c| c["blocks"][1]["content"][0]["marks"] = json!([{"color": "red"}]),
        ),
        ("bad-mark-size", "§4.2", "A size mark of 0.", |c| {
            c["blocks"][1]["content"][0]["marks"] = json!([{"size": 0}])
        }),
        (
            "bad-style-spacing",
            "§4.2.1",
            "A negative space_after.",
            |c| c["blocks"][1]["style"] = json!({"space_after": -10}),
        ),
        (
            "bad-style-align",
            "§4.2.1",
            "An alignment 1.0 does not define.",
            |c| c["blocks"][1]["style"] = json!({"align": "left"}),
        ),
        (
            "bad-colspan",
            "§4.2.2",
            "A table cell with colspan 0.",
            |c| {
                c["blocks"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"id": "t", "type": "table",
                "rows": [[{"blocks": [], "colspan": 0}]]}))
            },
        ),
        (
            "bad-column-width",
            "§4.2.2",
            "A table column width of 0.",
            |c| {
                c["blocks"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"id": "t", "type": "table",
                "widths": [0], "rows": [[[]]]}))
            },
        ),
        (
            "bad-page-columns",
            "§4.2.3",
            "A page setup with 0 columns.",
            |c| c["page"] = json!({"columns": 0}),
        ),
    ];
    for (name, section, description, edit) in bad {
        let mut chunks = reflow_chunks();
        edit_json(&mut chunks, "CONT", edit);
        s.reject(name, section, description, Raw::new(chunks).bytes());
    }

    let mut chunks = fixed_chunks();
    edit_json(&mut chunks, "LAYT", |l| {
        let items = l["pages"][0]["items"].as_array_mut().unwrap();
        for run in items.iter_mut().filter(|i| i["kind"] == "glyphs") {
            run["bold"] = json!(36);
            run["slant"] = json!(200);
        }
    });
    s.accept(
        "glyphs-bold-slant",
        "§4.3",
        "Glyph runs drawn in synthetic bold and italic.",
        Raw::new(chunks).bytes(),
    );

    // Attached files and annotations (§4.7, §4.8).
    let extras = || {
        let mut chunks = reflow_chunks();
        chunks.push(json_chunk(
            "atch",
            &json!({"files": [{"id": 1, "name": "الأرقام.csv", "mime": "text/csv",
                "description": "الأرقام الأصلية"}]}),
        ));
        chunks.push(chunk("file", 1, &b"a,b\n1,2\n"[..]));
        chunks.push(json_chunk(
            "anno",
            &json!({"annotations": [
                {"id": "n1", "kind": "highlight", "block": "b2", "range": [0, 4],
                 "text": "مهم", "author": "محمد", "date": "2026-12-13T10:00:00Z",
                 "color": "#FFF176"},
                {"id": "n2", "block": "b2", "text": "موافق", "reply_to": "n1"}
            ]}),
        ));
        chunks
    };
    s.accept(
        "attachments-and-annotations",
        "§4.7",
        "An attached file, a highlight and a reply to it.",
        Raw::new(extras()).bytes(),
    );
    let bad_extras: [Breaker; 5] = [
        (
            "bad-attachment-name",
            "§4.7",
            "An attached file whose name has a folder in it.",
            |c| c["files"][0]["name"] = json!("../run.sh"),
        ),
        (
            "bad-attachment-disguised",
            "§4.7",
            "An attached file whose name hides its extension with U+202E.",
            |c| c["files"][0]["name"] = json!("report\u{202E}fdp.exe"),
        ),
        (
            "attachment-without-file",
            "§4.7",
            "An attachment listed with no file chunk.",
            |c| c["files"][0]["id"] = json!(7),
        ),
        (
            "bad-annotation-range",
            "§4.8",
            "An annotation whose range runs past its block's text.",
            |_| {},
        ),
        (
            "annotation-on-missing-block",
            "§4.8",
            "An annotation on a block that does not exist.",
            |_| {},
        ),
    ];
    for (name, section, description, edit) in bad_extras {
        let mut chunks = extras();
        match name {
            "bad-annotation-range" => edit_json(&mut chunks, "anno", |a| {
                a["annotations"][0]["range"] = json!([0, 100000])
            }),
            "annotation-on-missing-block" => edit_json(&mut chunks, "anno", |a| {
                a["annotations"][0]["block"] = json!("nope")
            }),
            _ => edit_json(&mut chunks, "atch", edit),
        }
        s.reject(name, section, description, Raw::new(chunks).bytes());
    }

    // Internal links and a table of contents.
    let linked = || {
        explode(&typeset(
            "[TOC]\n\n# أول\n\nانظر [الثاني](#الثاني) أو [الموقع](https://iegy.net).\n\n# الثاني\n\nنص.\n",
            "a5",
            &[],
        ))
    };
    s.accept(
        "toc-and-links",
        "§4.2",
        "A table of contents, an internal link, an address and their link items.",
        Raw::new(linked()).bytes(),
    );
    let mut chunks = linked();
    edit_json(&mut chunks, "CONT", |c| {
        for b in c["blocks"].as_array_mut().unwrap() {
            for span in b["content"].as_array_mut().into_iter().flatten() {
                for m in span["marks"].as_array_mut().into_iter().flatten() {
                    if m.get("link")
                        .is_some_and(|l| l.as_str().is_some_and(|l| l.starts_with('#')))
                    {
                        m["link"] = json!("#nope");
                    }
                }
            }
        }
    });
    s.reject(
        "link-to-missing-block",
        "§4.2",
        "An internal link to a block that does not exist.",
        Raw::new(chunks).bytes(),
    );
    let mut chunks = linked();
    edit_json(&mut chunks, "LAYT", |l| {
        let items = l["pages"][0]["items"].as_array_mut().unwrap();
        let link = items.iter_mut().find(|i| i["kind"] == "link").unwrap();
        link["href"] = json!("#nope");
    });
    s.reject(
        "link-item-to-missing-block",
        "§4.3",
        "A link item whose internal target does not exist.",
        Raw::new(chunks).bytes(),
    );

    // Print colours.
    let printed = || {
        let mut chunks = reflow_chunks();
        edit_json(&mut chunks, "CONT", |c| {
            c["blocks"][1]["content"][0]["marks"] = json!([{"color": "cmyk(0, 100, 100, 0)"}]);
            c["blocks"][1]["style"] = json!({"background": "cmyk(0,0,10,0)"});
        });
        chunks
    };
    s.accept(
        "cmyk-colours",
        "§4.3",
        "Text and a background in CMYK print colours.",
        Raw::new(printed()).bytes(),
    );
    let mut chunks = printed();
    edit_json(&mut chunks, "CONT", |c| {
        c["blocks"][1]["content"][0]["marks"] = json!([{"color": "cmyk(0, 120, 0, 0)"}]);
    });
    s.reject(
        "cmyk-out-of-range",
        "§4.3",
        "A CMYK colour with a percent above 100.",
        Raw::new(chunks).bytes(),
    );

    // Forms (§4.2, §4.9).
    let form = || {
        explode(&typeset(
            "# استمارة\n\n```form\n{\"name\":\"city\",\"kind\":\"choice\",\"label\":\"المدينة\",\"options\":[\"القاهرة\",\"أسوان\"],\"required\":true}\n```\n\n```form\n{\"name\":\"agree\",\"kind\":\"checkbox\",\"label\":\"أوافق\"}\n```\n\n```form\n{\"name\":\"nick\",\"kind\":\"text\",\"label\":\"الاسم\",\"max_length\":8}\n```\n",
            "a5",
            &[],
        ))
    };
    s.accept(
        "form-fields",
        "§4.2",
        "Form fields: a choice, a checkbox and a line of text, with their boxes.",
        Raw::new(form()).bytes(),
    );
    let answered = |values: Value| {
        let mut chunks = form();
        chunks.push(json_chunk("form", &json!({ "values": values })));
        chunks
    };
    s.accept(
        "form-answers",
        "§4.9",
        "Answers to the fields, in the form chunk.",
        Raw::new(answered(
            json!({"city": "أسوان", "agree": true, "nick": "محمد"}),
        ))
        .bytes(),
    );
    for (name, description, values) in [
        (
            "form-answer-for-missing-field",
            "An answer for a field that does not exist.",
            json!({"nope": "x"}),
        ),
        (
            "form-answer-wrong-type",
            "Text given to a checkbox.",
            json!({"agree": "yes"}),
        ),
        (
            "form-answer-not-an-option",
            "A choice answered with something that is not one of its options.",
            json!({"city": "الجيزة"}),
        ),
        (
            "form-answer-too-long",
            "A text answer longer than the field's max_length.",
            json!({"nick": "عشرة أحرف طويلة"}),
        ),
    ] {
        s.reject(
            name,
            "§4.9",
            description,
            Raw::new(answered(values)).bytes(),
        );
    }
    let mut chunks = form();
    edit_json(&mut chunks, "CONT", |c| {
        c["blocks"][2]["name"] = json!("city")
    });
    s.reject(
        "form-duplicate-name",
        "§4.2",
        "Two fields with the same name.",
        Raw::new(chunks).bytes(),
    );
    let mut chunks = form();
    edit_json(&mut chunks, "CONT", |c| {
        c["blocks"][1]["options"] = json!([]);
    });
    s.reject(
        "form-choice-without-options",
        "§4.2",
        "A choice field with no options.",
        Raw::new(chunks).bytes(),
    );
    let mut chunks = form();
    edit_json(&mut chunks, "LAYT", |l| {
        let items = l["pages"][0]["items"].as_array_mut().unwrap();
        let f = items.iter_mut().find(|i| i["kind"] == "field").unwrap();
        f["block"] = json!("b1");
    });
    s.reject(
        "field-item-on-other-block",
        "§4.3",
        "A field item that names a block that is not a field.",
        Raw::new(chunks).bytes(),
    );

    // Equations.
    let math = || {
        explode(&typeset(
            "معادلة الجذر:\n\n$$\nx = (−b ± √(b² − 4ac)) / 2a\n$$\n",
            "a5",
            &[],
        ))
    };
    s.accept(
        "math",
        "§4.2",
        "A display equation, laid out left to right.",
        Raw::new(math()).bytes(),
    );
    let mut chunks = math();
    edit_json(&mut chunks, "CONT", |c| {
        c["blocks"][1]["text"] = json!("  ")
    });
    s.reject(
        "math-empty",
        "§4.2",
        "An equation with no text.",
        Raw::new(chunks).bytes(),
    );

    // Vector drawings.
    let drawn = || {
        explode(&typeset(
            "```svg\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"80\" height=\"40\" aria-label=\"مثلث ومنحنى\"><path d=\"M0 40 L40 0 L80 40 Z\" fill=\"#C62828\"/><path d=\"M0 20 Q40 -10 80 20\" fill=\"none\" stroke=\"#0969DA\" stroke-width=\"2\"/></svg>\n```\n",
            "a5",
            &[],
        ))
    };
    s.accept(
        "drawing",
        "§4.2",
        "A vector drawing and the path items it is laid out as.",
        Raw::new(drawn()).bytes(),
    );
    let bad_drawings: [Breaker; 3] = [
        (
            "drawing-relative-path",
            "§4.2",
            "Path data with a relative command.",
            |c| c["blocks"][0]["shapes"][0]["d"] = json!("M 0 0 l 10 10"),
        ),
        (
            "drawing-no-alt",
            "§4.2",
            "A drawing without a description.",
            |c| c["blocks"][0]["alt"] = json!(""),
        ),
        (
            "drawing-shape-paints-nothing",
            "§4.2",
            "A shape with neither fill nor stroke.",
            |c| {
                c["blocks"][0]["shapes"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("fill");
            },
        ),
    ];
    for (name, section, description, edit) in bad_drawings {
        let mut chunks = drawn();
        edit_json(&mut chunks, "CONT", edit);
        s.reject(name, section, description, Raw::new(chunks).bytes());
    }
    let mut chunks = drawn();
    edit_json(&mut chunks, "LAYT", |l| {
        let items = l["pages"][0]["items"].as_array_mut().unwrap();
        let p = items.iter_mut().find(|i| i["kind"] == "path").unwrap();
        p["d"] = json!("M 0 0 L 1.5 2");
    });
    s.reject(
        "path-item-bad-data",
        "§4.3",
        "A path item whose data has a decimal.",
        Raw::new(chunks).bytes(),
    );

    // Footnotes.
    let noted = || {
        explode(&typeset(
            "نص فيه حاشية[^1].\n\n[^1]: نص الحاشية.\n",
            "a5",
            &[],
        ))
    };
    s.accept(
        "footnote",
        "§4.2",
        "A footnote and its reference, drawn at the foot of the page.",
        Raw::new(noted()).bytes(),
    );
    let mut chunks = noted();
    edit_json(&mut chunks, "CONT", |c| {
        c["blocks"][0]["content"][1]["marks"] = json!([{"note": "nope"}]);
    });
    s.reject(
        "note-to-missing-footnote",
        "§4.2",
        "A footnote reference to a block that is not a footnote.",
        Raw::new(chunks).bytes(),
    );
    let mut chunks = noted();
    edit_json(&mut chunks, "CONT", |c| {
        let note = c["blocks"].as_array_mut().unwrap().pop().unwrap();
        c["blocks"][0] =
            json!({"id": "q", "type": "quote", "blocks": [c["blocks"][0].clone(), note]});
    });
    s.reject(
        "nested-footnote",
        "§4.2",
        "A footnote inside a quote.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = reflow_chunks();
    edit_json(&mut chunks, "MANI", |m| {
        m["profile"] = json!("fixed");
        m["page_count"] = json!(1);
    });
    s.reject(
        "fixed-without-layout",
        "§4.1",
        "The profile is fixed but there is no LAYT.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = fixed_chunks();
    edit_json(&mut chunks, "MANI", |m| m["page_count"] = json!(5));
    s.reject(
        "page-count-mismatch",
        "§4.1",
        "page_count does not match the layout.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = fixed_chunks();
    chunks.retain(|c| &c.ty != b"FONT");
    s.reject(
        "layout-font-missing",
        "§4.4",
        "The layout uses a font the file does not embed.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = fixed_chunks();
    chunks.retain(|c| &c.ty != b"IMAG");
    edit_json(&mut chunks, "CONT", |c| {
        // Keep the content valid on its own: only the layout names the picture.
        fn zero(v: &mut Value) {
            match v {
                Value::Object(o) => {
                    if o.get("type") == Some(&json!("image")) {
                        o.insert("image".into(), json!(0));
                    }
                    o.values_mut().for_each(zero);
                }
                Value::Array(a) => a.iter_mut().for_each(zero),
                _ => {}
            }
        }
        zero(c);
    });
    s.reject(
        "layout-image-missing",
        "§4.3",
        "The layout draws a picture the file does not have.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = fixed_chunks();
    edit_json(&mut chunks, "LAYT", |l| {
        let items = l["pages"][0]["items"].as_array_mut().unwrap();
        let run = items
            .iter_mut()
            .find(|i| i["kind"] == "glyphs" && i.get("block").is_some())
            .unwrap();
        run.as_object_mut().unwrap().remove("block");
    });
    s.reject(
        "decoration-with-clusters",
        "§4.3",
        "A glyph run without a block (decoration) that has clusters.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = fixed_chunks();
    edit_json(&mut chunks, "LAYT", |l| {
        let items = l["pages"][0]["items"].as_array_mut().unwrap();
        let run = items
            .iter_mut()
            .find(|i| i["kind"] == "glyphs" && i.get("block").is_some())
            .unwrap();
        run["block"] = json!("nope");
    });
    s.reject(
        "layout-unknown-block",
        "§4.3",
        "A glyph run names a block the content does not have.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = fixed_chunks();
    edit_json(&mut chunks, "LAYT", |l| {
        l["pages"][0]["items"][0]["color"] = json!("red")
    });
    s.reject(
        "bad-color",
        "§4.3",
        "A colour that is not #RRGGBB or #RRGGBBAA.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = reflow_chunks();
    edit_json(&mut chunks, "CONT", |c| {
        c["blocks"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "b3", "type": "image", "image": 1, "alt": "x"}));
    });
    chunks.push(chunk("IMAG", 1, png_header(20_000, 10)));
    s.reject(
        "image-too-wide",
        "§4.5",
        "A picture wider than 16384 pixels.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = reflow_chunks();
    edit_json(&mut chunks, "CONT", |c| {
        c["blocks"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "b3", "type": "image", "image": 1, "alt": "x"}));
    });
    chunks.push(chunk("IMAG", 1, png_header(10_000, 10_000)));
    s.reject(
        "image-too-many-pixels",
        "§4.5",
        "A picture of more than 64,000,000 pixels.",
        Raw::new(chunks).bytes(),
    );

    let mut chunks = reflow_chunks();
    edit_json(&mut chunks, "CONT", |c| {
        c["blocks"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "b3", "type": "image", "image": 1, "alt": "x"}));
    });
    chunks.push(chunk("IMAG", 1, b"GIF89a not allowed".to_vec()));
    s.reject(
        "image-unknown-format",
        "§4.5",
        "A picture that is not PNG, JPEG or WebP.",
        Raw::new(chunks).bytes(),
    );

    // -------------------------------------------------- invalid: encryption
    let mut chunks = explode_raw(&locked);
    chunks.push(chunk("xtra", 0, b"plain".to_vec()));
    let c = s.reject(
        "encrypted-plain-chunk",
        "§7.2",
        "An encrypted file that also holds an unencrypted chunk.",
        Raw::new(chunks).bytes(),
    );
    c.password = Some("كلمة-سر".into());

    let mut chunks = explode_raw(&locked);
    edit_json(&mut chunks, "LOCK", |l| {
        l["recipients"][0]["m_kib"] = json!(1_048_576)
    });
    let c = s.reject(
        "encrypted-kdf-too-costly",
        "§7.2",
        "Argon2 memory above 524288 KiB.",
        Raw::new(chunks).bytes(),
    );
    c.password = Some("كلمة-سر".into());

    s
}

/// The chunks of a file exactly as stored (encrypted ones stay encrypted),
/// flags and encodings kept.
fn explode_raw(bytes: &[u8]) -> Vec<Chunk> {
    let file = TmoFile::parse(bytes.to_vec()).unwrap();
    file.entries()
        .iter()
        .map(|e| Chunk {
            ty: e.ty.as_str().as_bytes().try_into().unwrap(),
            id: e.id,
            encoding: e.encoding as u16,
            flags: e.flags,
            data: file.stored(e).unwrap().to_vec(),
            raw_len: Some(e.raw_len),
            crc: None,
            offset: None,
        })
        .collect()
}

/// The signed file rewritten as one revision, with its signature's value
/// altered.
fn altered_signature(signed: &[u8]) -> Vec<u8> {
    let mut chunks = explode_raw(signed);
    let sign = chunks.iter_mut().find(|c| &c.ty == b"sign").unwrap();
    let mut payload: Value = serde_json::from_slice(&sign.data).unwrap();
    let mut chars: Vec<char> = payload["signature"].as_str().unwrap().chars().collect();
    chars[10] = if chars[10] == 'A' { 'B' } else { 'A' };
    payload["signature"] = json!(chars.into_iter().collect::<String>());
    sign.data = serde_json::to_vec(&payload).unwrap();
    sign.raw_len = None;
    Raw::new(chunks).bytes()
}

// ------------------------------------------------------------ checking

fn check_case(case: &Case, bytes: Vec<u8>) -> Result<(), String> {
    let opened = Opened::open(bytes, case.password.as_deref()).and_then(|o| {
        for i in 0..o.page_count() {
            o.page_svg(i)?;
        }
        Ok(o)
    });
    match (case.expect.as_str(), opened) {
        ("reject", Ok(_)) => Err("opened, but should be refused".into()),
        ("reject", Err(e)) => {
            if std::env::var_os("TMO_CONFORMANCE_VERBOSE").is_some() {
                println!("      refused: {e}");
            }
            Ok(())
        }
        ("accept", Err(e)) => Err(format!("refused: {e}")),
        ("accept", Ok(o)) => {
            if let Some(p) = case.pages {
                if o.page_count() != p {
                    return Err(format!("{} pages, expected {p}", o.page_count()));
                }
            }
            if let Some(t) = &case.text {
                if !o.plain_text().starts_with(t.as_str()) {
                    return Err(format!(
                        "text starts {:?}",
                        o.plain_text().chars().take(30).collect::<String>()
                    ));
                }
            }
            if let Some(want) = &case.signatures {
                let info: Value = serde_json::from_str(o.info()).unwrap();
                let got: Vec<String> = info["signatures"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|s| s["status"]["kind"].as_str().unwrap_or("?").to_owned())
                    .collect();
                if &got != want {
                    return Err(format!("signatures {got:?}, expected {want:?}"));
                }
            }
            Ok(())
        }
        (other, _) => Err(format!("unknown expectation {other}")),
    }
}

fn check(dir: &Path) -> usize {
    let manifest: Vec<Case> =
        serde_json::from_slice(&std::fs::read(dir.join("manifest.json")).unwrap()).unwrap();
    let mut failed = 0;
    for case in &manifest {
        let bytes = std::fs::read(dir.join(&case.file)).unwrap();
        match check_case(case, bytes) {
            Ok(()) => println!("ok    {}", case.file),
            Err(e) => {
                failed += 1;
                println!("FAIL  {} [{} {}]: {e}", case.file, case.level, case.section);
            }
        }
    }
    println!("{} files, {} failed", manifest.len(), failed);
    failed
}

fn write(dir: &Path) {
    let suite = generate();
    for sub in ["valid", "invalid"] {
        let d = dir.join(sub);
        if d.exists() {
            std::fs::remove_dir_all(&d).unwrap();
        }
        std::fs::create_dir_all(&d).unwrap();
    }
    let mut cases = Vec::new();
    for (case, bytes) in suite.cases {
        std::fs::write(dir.join(&case.file), bytes).unwrap();
        cases.push(case);
    }
    let mut text = serde_json::to_string_pretty(&cases).unwrap();
    text.push('\n');
    std::fs::write(dir.join("manifest.json"), text).unwrap();
    println!("wrote {} files to {}", cases.len(), dir.display());
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1..).unwrap_or_default() {
        [cmd, dir] if cmd == "generate" => write(Path::new(dir)),
        [cmd, dir] if cmd == "check" => {
            if check(Path::new(dir)) > 0 {
                std::process::exit(1);
            }
        }
        _ => {
            eprintln!("usage: tmo-conformance generate|check <dir>");
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    /// The files in the repository pass with the reference reader.
    #[test]
    fn the_reference_reader_conforms() {
        let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
        assert_eq!(super::check(dir), 0);
    }
}
