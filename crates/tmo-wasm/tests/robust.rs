// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! Damaged files never crash a reader. Every valid conformance file and
//! example is taken apart, one value of one of its JSON chunks is changed
//! (a huge, negative or wrong-typed value, an emptied list, a missing key),
//! the file is put back together with good checksums, and opened: it must
//! be refused or shown, page by page, as text and as PDF, without a panic.
//!
//! `TMO_ROBUST_ROUNDS` sets the changes per file (default 25).

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

use serde_json::Value;
use tmo_core::chunk::ChunkType;
use tmo_core::TmoFile;
use tmo_wasm::Opened;

/// A small, fixed random sequence, so a failure can be found again.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// A chunk: type, id and decoded bytes.
type Part = ([u8; 4], u32, Vec<u8>);

/// The chunks of a file's latest revision.
fn chunks(bytes: Vec<u8>) -> Option<Vec<Part>> {
    let file = TmoFile::parse(bytes).ok()?;
    if file.has(ChunkType::LOCK, 0) {
        return None;
    }
    let mut out = Vec::new();
    for e in file.entries() {
        out.push((e.ty.as_bytes(), e.id, file.decode(e).ok()?));
    }
    Some(out)
}

/// A one-revision file of stored chunks, checksums and all.
fn assemble(chunks: &[Part]) -> Vec<u8> {
    let mut f = Vec::new();
    f.extend_from_slice(&[0x89, b'T', b'M', b'O', 0x0D, 0x0A, 0x1A, 0x0A]);
    f.extend_from_slice(&1u16.to_le_bytes());
    f.extend_from_slice(&0u16.to_le_bytes());
    f.extend_from_slice(&0u32.to_le_bytes());
    let crc = crc32fast::hash(&f);
    f.extend_from_slice(&crc.to_le_bytes());
    let mut at = Vec::new();
    for (_, _, data) in chunks {
        at.push(f.len() as u64);
        f.extend_from_slice(data);
    }
    let table = f.len();
    f.extend_from_slice(b"TBL1");
    f.extend_from_slice(&1u32.to_le_bytes());
    f.extend_from_slice(&0u64.to_le_bytes());
    f.extend_from_slice(&(chunks.len() as u32).to_le_bytes());
    for ((ty, id, data), off) in chunks.iter().zip(at) {
        f.extend_from_slice(ty);
        f.extend_from_slice(&id.to_le_bytes());
        f.extend_from_slice(&0u16.to_le_bytes());
        f.extend_from_slice(&0u16.to_le_bytes());
        f.extend_from_slice(&crc32fast::hash(data).to_le_bytes());
        f.extend_from_slice(&off.to_le_bytes());
        f.extend_from_slice(&(data.len() as u64).to_le_bytes());
        f.extend_from_slice(&(data.len() as u64).to_le_bytes());
    }
    let crc = crc32fast::hash(&f[table..]);
    f.extend_from_slice(&crc.to_le_bytes());
    let len = (f.len() - table) as u64;
    f.extend_from_slice(&(table as u64).to_le_bytes());
    f.extend_from_slice(&len.to_le_bytes());
    f.extend_from_slice(b"TMO_END\0");
    f
}

/// Every value in a JSON tree, by path.
fn paths(v: &Value, here: &mut Vec<Value>, out: &mut Vec<Vec<Value>>) {
    out.push(here.clone());
    match v {
        Value::Object(o) => {
            for (k, x) in o {
                here.push(Value::String(k.clone()));
                paths(x, here, out);
                here.pop();
            }
        }
        Value::Array(a) => {
            for (i, x) in a.iter().enumerate().take(200) {
                here.push(Value::from(i));
                paths(x, here, out);
                here.pop();
            }
        }
        _ => {}
    }
}

fn at<'a>(v: &'a mut Value, path: &[Value]) -> &'a mut Value {
    path.iter().fold(v, |v, k| match k {
        Value::String(s) => &mut v[s.as_str()],
        _ => &mut v[k.as_u64().unwrap() as usize],
    })
}

/// Changes one value of `v` at random.
fn damage(v: &mut Value, rng: &mut Rng) -> String {
    let mut all = Vec::new();
    paths(v, &mut Vec::new(), &mut all);
    let path = all[rng.below(all.len())].clone();
    let target = at(v, &path);
    let pick = rng.below(16);
    *target = match (pick, &*target) {
        (0, _) => Value::Null,
        (1, _) => Value::from(0),
        (2, _) => Value::from(-1),
        (3, _) => Value::from(i32::MAX),
        (4, _) => Value::from(i64::MIN),
        (5, _) => Value::from(u64::MAX),
        (6, _) => Value::from(1e308),
        (7, _) => Value::from(""),
        (8, _) => Value::from("x".repeat(5000)),
        (9, _) => Value::from("#GGGGGG"),
        (10, _) => Value::Array(vec![]),
        (11, _) => serde_json::json!({}),
        (12, Value::Array(a)) if !a.is_empty() => {
            let mut a = a.clone();
            a.push(a[0].clone());
            Value::Array(a)
        }
        (13, Value::Object(o)) if !o.is_empty() => {
            let mut o = o.clone();
            let key = o.keys().nth(rng.below(o.len())).unwrap().clone();
            o.remove(&key);
            Value::Object(o)
        }
        (14, _) => Value::from(true),
        _ => Value::from(-123456789),
    };
    format!("{path:?} -> {}", pick)
}

/// Opens a file and uses all of it; panics are what the test looks for.
fn exercise(bytes: Vec<u8>, pdf: bool) -> bool {
    let Ok(doc) = Opened::open(bytes, None) else {
        return false;
    };
    for i in 0..doc.page_count().min(20) {
        let _ = doc.page_svg(i);
        let _ = doc.text_layer(i);
        let _ = doc.page_size(i);
    }
    let _ = doc.outline();
    let _ = doc.plain_text();
    let _ = doc.fields();
    let _ = doc.annotations();
    let _ = doc.attachments();
    let _ = doc.content_json();
    if pdf {
        let _ = doc.to_pdf("x.tmo");
    }
    true
}

#[test]
fn damaged_files_are_refused_or_shown_never_crash() {
    let rounds: usize = std::env::var("TMO_ROBUST_ROUNDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(25);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files: Vec<_> = std::fs::read_dir(root.join("conformance/valid"))
        .unwrap()
        .chain(std::fs::read_dir(root.join("examples")).unwrap())
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "tmo"))
        .collect();
    files.sort();
    let mut rng = Rng(0x7A3D_51C9_E2F0_1B44);
    let mut tried = 0;
    let mut opened = 0;
    let mut changed = 0;
    let mut failures = Vec::new();
    for file in &files {
        let Some(parts) = chunks(std::fs::read(file).unwrap()) else {
            continue;
        };
        let json: Vec<usize> = (0..parts.len())
            .filter(|&i| parts[i].2.first() == Some(&b'{'))
            .collect();
        for round in 0..rounds {
            let mut parts = parts.clone();
            let i = json[rng.below(json.len())];
            let mut v: Value = serde_json::from_slice(&parts[i].2).unwrap();
            let what = damage(&mut v, &mut rng);
            parts[i].2 = serde_json::to_vec(&v).unwrap();
            let bytes = assemble(&parts);
            tried += 1;
            changed += 1;
            let pdf = round % 5 == 0;
            match catch_unwind(AssertUnwindSafe(|| exercise(bytes, pdf))) {
                Ok(true) => opened += 1,
                Ok(false) => {}
                Err(_) => failures.push(format!(
                    "{} {} {what}",
                    file.file_name().unwrap().to_string_lossy(),
                    String::from_utf8_lossy(&parts[i].0)
                )),
            }
        }
        // Bytes changed at random, checksums left as they are.
        for _ in 0..rounds {
            let mut bytes = std::fs::read(file).unwrap();
            for _ in 0..1 + rng.below(4) {
                let k = rng.below(bytes.len());
                bytes[k] ^= 1 << rng.below(8);
            }
            tried += 1;
            if catch_unwind(AssertUnwindSafe(|| exercise(bytes, false))).is_err() {
                failures.push(format!(
                    "{} bytes",
                    file.file_name().unwrap().to_string_lossy()
                ));
            }
        }
    }
    eprintln!("{tried} damaged files; {opened} of {changed} with a changed value still opened");
    // Most changes are refused (a wrong type, an empty language), but
    // enough must open that drawing, not only parsing, is tested.
    assert!(
        opened * 20 > changed,
        "too few damaged files opened: {opened}"
    );
    assert!(
        failures.is_empty(),
        "{} of {tried} damaged files crashed the reader:\n{}",
        failures.len(),
        failures.join("\n")
    );
}
