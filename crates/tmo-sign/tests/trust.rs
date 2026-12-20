// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

use tmo_core::format::FLAG_ENCRYPTED;
use tmo_core::{ChunkType, Document, Encoding, TmoFile, Writer};
use tmo_sign::*;

const FAST: KdfParams = KdfParams {
    m_kib: 256,
    t: 1,
    p: 1,
};

fn sample() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/report-ar.tmo"
    ))
    .unwrap()
}

fn parse(b: Vec<u8>) -> TmoFile {
    TmoFile::parse(b).unwrap()
}

#[test]
fn key_round_trip() {
    let k = SecretKey::generate().unwrap();
    let text = k.to_text();
    let k2 = SecretKey::from_text(&text).unwrap();
    assert_eq!(k.public(), k2.public());
    let p = PublicKey::from_base64(&k.public().to_base64()).unwrap();
    assert_eq!(p, k.public());
    assert_eq!(p.fingerprint().len(), 24);
    assert!(SecretKey::from_text("nonsense").is_err());
}

#[test]
fn sign_and_verify() {
    let k = SecretKey::generate().unwrap();
    let signed = sign(sample(), &k, Some("محمد حسين"), Some(&now_rfc3339())).unwrap();
    let file = parse(signed);
    // The document still opens and keeps its content.
    Document::from_file(&file).unwrap();
    let r = verify(&file).unwrap();
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].status, Status::Valid);
    assert_eq!(r[0].signer.as_deref(), Some("محمد حسين"));
    assert_eq!(r[0].fingerprint, Some(k.public().fingerprint()));
    assert!(!r[0].removed);
    assert!(r[0].changes.is_empty());

    // A second signer co-signs; both stay valid.
    let k2 = SecretKey::generate().unwrap();
    let file = parse(sign(file.into_bytes(), &k2, Some("شاهد"), None).unwrap());
    let r = verify(&file).unwrap();
    assert_eq!(r.len(), 2);
    assert!(r.iter().all(|s| s.status == Status::Valid));
}

#[test]
fn unsigned_file_has_no_signatures() {
    assert!(verify(&parse(sample())).unwrap().is_empty());
}

#[test]
fn change_after_signing_is_reported() {
    let k = SecretKey::generate().unwrap();
    let signed = sign(sample(), &k, Some("A"), None).unwrap();
    let mut w = Writer::update(signed).unwrap();
    w.add_chunk(
        ChunkType::META,
        0,
        br#"{"title":"changed"}"#,
        Encoding::Stored,
    )
    .unwrap();
    let file = parse(w.finish().unwrap());
    let r = verify(&file).unwrap();
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].status, Status::ModifiedAfterSigning);
    assert_eq!(r[0].changes.len(), 1);
    assert_eq!(r[0].changes[0].chunk, "meta");
}

#[test]
fn removed_signature_is_still_found() {
    let k = SecretKey::generate().unwrap();
    let signed = parse(sign(sample(), &k, None, None).unwrap());
    let id = signed
        .entries()
        .iter()
        .find(|e| e.ty == ChunkType::SIGN)
        .unwrap()
        .id;
    let mut w = Writer::update(signed.into_bytes()).unwrap();
    assert!(w.remove_chunk(ChunkType::SIGN, id));
    let file = parse(w.finish().unwrap());
    let r = verify(&file).unwrap();
    assert_eq!(r.len(), 1);
    assert!(r[0].removed);
    assert_eq!(r[0].status, Status::Valid);
}

#[test]
fn forged_signature_is_invalid() {
    let k = SecretKey::generate().unwrap();
    let file = parse(sign(sample(), &k, Some("A"), None).unwrap());
    let e = file
        .entries()
        .iter()
        .find(|e| e.ty == ChunkType::SIGN)
        .unwrap();
    let mut p: SignPayload = serde_json::from_slice(&file.decode(e).unwrap()).unwrap();
    let id = e.id;
    // Claim a different signer name: the signature no longer matches.
    p.signer = Some("B".into());
    let mut w = Writer::update(file.into_bytes()).unwrap();
    w.add_chunk(
        ChunkType::SIGN,
        id,
        &serde_json::to_vec(&p).unwrap(),
        Encoding::Stored,
    )
    .unwrap();
    let file = parse(w.finish().unwrap());
    let r = verify(&file).unwrap();
    assert!(r.iter().any(|s| matches!(s.status, Status::Invalid(_))));
    // Swapping in another key also fails.
    let other = SecretKey::generate().unwrap();
    p.signer = Some("A".into());
    p.public_key = other.public().to_base64();
    let mut w = Writer::update(file.into_bytes()).unwrap();
    w.add_chunk(
        ChunkType::SIGN,
        id,
        &serde_json::to_vec(&p).unwrap(),
        Encoding::Stored,
    )
    .unwrap();
    let r = verify(&parse(w.finish().unwrap())).unwrap();
    assert!(r
        .iter()
        .filter(|s| !s.removed)
        .all(|s| matches!(s.status, Status::Invalid(_))));
}

#[test]
fn tampered_bytes_do_not_verify() {
    // Flip a byte inside the signed revision but fix nothing else: the
    // reader's CRC check catches it before signatures are considered.
    let k = SecretKey::generate().unwrap();
    let mut b = sign(sample(), &k, None, None).unwrap();
    b[100] ^= 1;
    if let Ok(f) = TmoFile::parse(b) {
        assert!(verify(&f).is_err() || f.verify_all().is_err());
    }
}

#[test]
fn encrypt_decrypt_round_trip() {
    let plain = parse(sample());
    let enc = parse(encrypt(&plain, "كلمة سر", FAST).unwrap());
    assert!(is_encrypted(&enc));
    assert!(!is_encrypted(&plain));
    // Every chunk but LOCK is encrypted, and no plaintext leaks.
    for e in enc.entries() {
        assert_eq!(e.flags & FLAG_ENCRYPTED != 0, e.ty != ChunkType::LOCK);
    }
    assert!(Document::from_file(&enc).is_err());
    enc.verify_all().unwrap();
    let needle = "المستند".as_bytes();
    assert!(!enc.bytes().windows(needle.len()).any(|w| w == needle));

    let dec = parse(decrypt(&enc, "كلمة سر").unwrap());
    let a = Document::from_file(&plain).unwrap();
    let b = Document::from_file(&dec).unwrap();
    assert_eq!(a.content.plain_text(), b.content.plain_text());
    assert_eq!(dec.entries().len(), plain.entries().len());
    for (x, y) in dec.entries().iter().zip(plain.entries()) {
        assert_eq!(dec.decode(x).unwrap(), plain.decode(y).unwrap());
    }
    assert!(matches!(
        encrypt(&enc, "x", FAST),
        Err(TrustError::AlreadyEncrypted)
    ));
    assert!(matches!(
        decrypt(&plain, "x"),
        Err(TrustError::NotEncrypted)
    ));
}

#[test]
fn wrong_password_fails() {
    let enc = parse(encrypt(&parse(sample()), "right", FAST).unwrap());
    assert!(matches!(
        decrypt(&enc, "wrong"),
        Err(TrustError::WrongPassword)
    ));
}

#[test]
fn swapped_chunks_are_rejected() {
    let enc = parse(encrypt(&parse(sample()), "pw", FAST).unwrap());
    // Put the encrypted CONT bytes in place of the LAYT chunk, with LAYT's
    // header fields: the chunk AAD no longer matches.
    let cont = enc.entry(ChunkType::CONT, 0).unwrap().clone();
    let layt = enc.entry(ChunkType::LAYT, 0).unwrap().clone();
    let cont_bytes = enc.stored(&cont).unwrap().to_vec();
    let mut w = Writer::update(enc.into_bytes()).unwrap();
    w.add_stored_chunk(
        ChunkType::LAYT,
        0,
        &cont_bytes,
        layt.encoding,
        FLAG_ENCRYPTED,
        layt.raw_len,
    )
    .unwrap();
    let file = parse(w.finish().unwrap());
    assert!(matches!(
        decrypt(&file, "pw"),
        Err(TrustError::BadChunk(..))
    ));
}

#[test]
fn injected_plain_chunk_is_rejected() {
    let enc = parse(encrypt(&parse(sample()), "pw", FAST).unwrap());
    let mut w = Writer::update(enc.into_bytes()).unwrap();
    w.add_chunk(ChunkType::META, 0, br#"{"title":"x"}"#, Encoding::Stored)
        .unwrap();
    let file = parse(w.finish().unwrap());
    assert!(matches!(
        decrypt(&file, "pw"),
        Err(TrustError::PlainChunk(..))
    ));
}

#[test]
fn removed_encrypted_chunk_is_rejected() {
    let enc = parse(encrypt(&parse(sample()), "pw", FAST).unwrap());
    let mut w = Writer::update(enc.into_bytes()).unwrap();
    assert!(w.remove_chunk(ChunkType::LAYT, 0));
    let file = parse(w.finish().unwrap());
    // The wrapped key is bound to the list of encrypted chunks.
    assert!(matches!(
        decrypt(&file, "pw"),
        Err(TrustError::WrongPassword)
    ));
}

#[test]
fn signed_encrypted_file_verifies_without_password() {
    let k = SecretKey::generate().unwrap();
    let enc = encrypt(&parse(sample()), "pw", FAST).unwrap();
    let file = parse(sign(enc, &k, Some("A"), None).unwrap());
    let r = verify(&file).unwrap();
    assert_eq!(r[0].status, Status::Valid);
    // Decryption ignores the signature chunk.
    let dec = parse(decrypt(&file, "pw").unwrap());
    Document::from_file(&dec).unwrap();
}

#[test]
fn hostile_kdf_parameters_are_refused() {
    let enc = parse(encrypt(&parse(sample()), "pw", FAST).unwrap());
    let lock = enc.read_chunk(ChunkType::LOCK, 0).unwrap();
    let text = String::from_utf8(lock)
        .unwrap()
        .replace("\"m_kib\": 256", "\"m_kib\": 4000000");
    let mut w = Writer::update(enc.into_bytes()).unwrap();
    w.add_chunk(ChunkType::LOCK, 0, text.as_bytes(), Encoding::Stored)
        .unwrap();
    let file = parse(w.finish().unwrap());
    assert!(matches!(decrypt(&file, "pw"), Err(TrustError::BadLock(_))));
}

#[test]
fn time_format() {
    let t = now_rfc3339();
    assert_eq!(t.len(), 20);
    assert!(t.starts_with("20") && t.ends_with('Z'));
}

/// The example with a file attached and then removed again, as two new
/// revisions: the removed file is still in the second.
fn with_removed_file(bytes: Vec<u8>) -> Vec<u8> {
    let doc = Document::from_file(&parse(bytes.clone())).unwrap();
    let mut more = doc.clone();
    more.attachments.insert(
        1,
        tmo_core::Attachment::new("secret.txt", b"salaries 7731".to_vec()),
    );
    let attached = more.write_extras(bytes).unwrap();
    doc.write_extras(attached).unwrap()
}

fn holds_secret(file: &TmoFile) -> bool {
    file.revisions().unwrap().iter().any(|r| {
        r.entries
            .iter()
            .any(|e| e.ty == ChunkType::FILE && file.decode(e).unwrap() == b"salaries 7731")
    })
}

#[test]
fn shared_files_leave_what_was_removed_behind() {
    let file = parse(with_removed_file(sample()));
    assert_eq!(file.revisions().unwrap().len(), 3);
    assert!(holds_secret(&file));
    assert!(!has_signatures(&file));

    let shared = parse(for_sharing(&file).unwrap().into_owned());
    assert_eq!(shared.revisions().unwrap().len(), 1);
    assert!(!holds_secret(&shared));
    assert_eq!(
        Document::from_file(&shared).unwrap(),
        Document::from_file(&file).unwrap()
    );
    // A file with one revision is handed on as it is.
    let one = parse(sample());
    assert_eq!(for_sharing(&one).unwrap().as_ref(), one.bytes());

    // A signed file keeps its revisions, which its signatures need.
    let k = SecretKey::generate().unwrap();
    let signed = parse(with_removed_file(sign(sample(), &k, None, None).unwrap()));
    assert!(has_signatures(&signed));
    assert_eq!(for_sharing(&signed).unwrap().as_ref(), signed.bytes());
    assert_eq!(verify(&signed).unwrap()[0].status, Status::Valid);
}

#[test]
fn an_encrypted_file_compacts_and_still_opens() {
    let enc = encrypt(&parse(sample()), "pw", FAST).unwrap();
    let signed = parse(sign(enc, &SecretKey::generate().unwrap(), None, None).unwrap());
    assert_eq!(signed.revisions().unwrap().len(), 2);
    let compact = parse(Writer::compact(&signed).unwrap());
    assert_eq!(compact.revisions().unwrap().len(), 1);
    assert!(is_encrypted(&compact) && !has_signatures(&compact));
    let dec = parse(decrypt(&compact, "pw").unwrap());
    assert_eq!(
        Document::from_file(&dec).unwrap(),
        Document::from_file(&parse(sample())).unwrap()
    );
}
