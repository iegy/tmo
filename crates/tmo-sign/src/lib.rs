// Copyright (c) 2026 Mohammed Hussein (https://iegy.net)
// SPDX-License-Identifier: Apache-2.0

//! # tmo-sign
//!
//! Trust for TMO documents (spec §7): digital signatures and password
//! encryption. All cryptography comes from audited, widely used libraries
//! (Ed25519 from `ed25519-dalek`, AES-256-GCM from `aes-gcm`, Argon2id from
//! `argon2`, SHA-256 from `sha2`); this crate only defines how they apply
//! to the format.
//!
//! ## Signatures
//!
//! A signature covers the *revision digest*: a SHA-256 over every chunk of
//! a revision except signatures. Signing appends a new revision holding a
//! `sign` chunk, so the signed bytes never change. Verification tells apart
//! three cases PDF readers often blur: the signature is valid and covers the
//! document as it is now; it is valid but the document was changed after
//! signing (and what changed); or it is not valid.
//!
//! ## Encryption
//!
//! Every chunk except `LOCK` and `sign` is encrypted with AES-256-GCM under
//! a random content key. The content key is wrapped with a key derived from
//! the password by Argon2id. Each chunk's ciphertext is bound to its type,
//! id, encoding and length, and the wrapped key is bound to the list of
//! encrypted chunks, so chunks cannot be swapped, added or removed without
//! the password.

use std::collections::{BTreeMap, HashSet};

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
#[cfg(feature = "write")]
use tmo_core::format::FLAG_ENCRYPTED;
use tmo_core::{ChunkEntry, ChunkType, Encoding, Revision, TmoFile, Writer};
use zeroize::Zeroizing;

#[derive(Debug, thiserror::Error)]
pub enum TrustError {
    #[error(transparent)]
    Core(#[from] tmo_core::Error),
    #[error("wrong password, or the encrypted file was changed")]
    WrongPassword,
    #[error("the document is not encrypted")]
    NotEncrypted,
    #[error("the document is already encrypted")]
    AlreadyEncrypted,
    #[error("invalid LOCK chunk: {0}")]
    BadLock(String),
    #[error("invalid key: {0}")]
    BadKey(String),
    #[error("chunk `{0}` #{1} is not encrypted in an encrypted document")]
    PlainChunk(ChunkType, u32),
    #[error("chunk `{0}` #{1} cannot be decrypted")]
    BadChunk(ChunkType, u32),
    #[error("no random numbers available: {0}")]
    Random(String),
}

pub type Result<T> = std::result::Result<T, TrustError>;

// ---------------------------------------------------------------------------
// Revision digest
// ---------------------------------------------------------------------------

const DIGEST_DOMAIN: &[u8] = b"TMO digest v1\0";
const SIGN_DOMAIN: &[u8] = b"TMO signature v1\0";

/// The hash of one chunk's payload: the decoded bytes, or the stored bytes
/// for an encrypted chunk (so signatures verify without the password).
fn chunk_hash(file: &TmoFile, e: &ChunkEntry) -> Result<[u8; 32]> {
    let payload = if e.is_encrypted() {
        file.stored(e)?.to_vec()
    } else {
        file.decode(e)?
    };
    Ok(Sha256::digest(&payload).into())
}

/// Hashes of every non-signature chunk of a revision, by `(type, id)`.
fn chunk_hashes(file: &TmoFile, rev: &Revision) -> Result<BTreeMap<(ChunkType, u32), [u8; 32]>> {
    let mut out = BTreeMap::new();
    for e in &rev.entries {
        if e.ty != ChunkType::SIGN {
            out.insert((e.ty, e.id), chunk_hash(file, e)?);
        }
    }
    Ok(out)
}

fn digest_of(rev: &Revision, hashes: &BTreeMap<(ChunkType, u32), [u8; 32]>) -> [u8; 32] {
    let flags: BTreeMap<(ChunkType, u32), u16> = rev
        .entries
        .iter()
        .map(|e| ((e.ty, e.id), e.flags))
        .collect();
    let mut h = Sha256::new();
    h.update(DIGEST_DOMAIN);
    h.update((hashes.len() as u32).to_le_bytes());
    for ((ty, id), hash) in hashes {
        h.update(ty.as_bytes());
        h.update(id.to_le_bytes());
        h.update(flags[&(*ty, *id)].to_le_bytes());
        h.update(hash);
    }
    h.finalize().into()
}

/// The revision digest of spec §7.1.
pub fn revision_digest(file: &TmoFile, rev: &Revision) -> Result<[u8; 32]> {
    Ok(digest_of(rev, &chunk_hashes(file, rev)?))
}

/// The exact bytes an Ed25519 signature signs.
fn signed_message(revision: u32, digest: &[u8; 32], time: &str, signer: &str) -> Vec<u8> {
    let mut m = Vec::with_capacity(SIGN_DOMAIN.len() + 40 + time.len() + signer.len());
    m.extend_from_slice(SIGN_DOMAIN);
    m.extend_from_slice(&revision.to_le_bytes());
    m.extend_from_slice(digest);
    for s in [time, signer] {
        m.extend_from_slice(&(s.len() as u16).to_le_bytes());
        m.extend_from_slice(s.as_bytes());
    }
    m
}

// ---------------------------------------------------------------------------
// Keys
// ---------------------------------------------------------------------------

const SECRET_HEADER: &str = "TMO ed25519 secret key v1";

/// A signer's public key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PublicKey(VerifyingKey);

impl PublicKey {
    pub fn from_base64(s: &str) -> Result<Self> {
        let bytes: [u8; 32] = B64
            .decode(s.trim())
            .map_err(|e| TrustError::BadKey(e.to_string()))?
            .try_into()
            .map_err(|_| TrustError::BadKey("a public key is 32 bytes".into()))?;
        VerifyingKey::from_bytes(&bytes)
            .map(PublicKey)
            .map_err(|e| TrustError::BadKey(e.to_string()))
    }

    pub fn to_base64(&self) -> String {
        B64.encode(self.0.as_bytes())
    }

    /// A short, readable identifier to compare keys by eye or by phone:
    /// the first 10 bytes of SHA-256 of the key, in groups of four.
    pub fn fingerprint(&self) -> String {
        let d = Sha256::digest(self.0.as_bytes());
        d[..10]
            .chunks(2)
            .map(|c| format!("{:02X}{:02X}", c[0], c[1]))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// A signer's secret key. Its memory is wiped when dropped.
pub struct SecretKey(ed25519_dalek::SigningKey);

impl SecretKey {
    /// A new random key.
    #[cfg(feature = "write")]
    pub fn generate() -> Result<Self> {
        let mut seed = Zeroizing::new([0u8; 32]);
        random(&mut *seed)?;
        Ok(SecretKey(ed25519_dalek::SigningKey::from_bytes(&seed)))
    }

    /// Reads the text form written by [`SecretKey::to_text`].
    pub fn from_text(text: &str) -> Result<Self> {
        let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
        if lines.next() != Some(SECRET_HEADER) {
            return Err(TrustError::BadKey("not a TMO secret key file".into()));
        }
        let seed = Zeroizing::new(
            B64.decode(lines.next().unwrap_or_default())
                .map_err(|e| TrustError::BadKey(e.to_string()))?,
        );
        let seed: &[u8; 32] = seed
            .as_slice()
            .try_into()
            .map_err(|_| TrustError::BadKey("a secret key is 32 bytes".into()))?;
        Ok(SecretKey(ed25519_dalek::SigningKey::from_bytes(seed)))
    }

    /// The text form of the key, to keep in a private file.
    pub fn to_text(&self) -> Zeroizing<String> {
        Zeroizing::new(format!(
            "{SECRET_HEADER}\n{}\n",
            B64.encode(self.0.to_bytes())
        ))
    }

    pub fn public(&self) -> PublicKey {
        PublicKey(self.0.verifying_key())
    }
}

#[cfg(feature = "write")]
fn random(buf: &mut [u8]) -> Result<()> {
    getrandom::getrandom(buf).map_err(|e| TrustError::Random(e.to_string()))
}

// ---------------------------------------------------------------------------
// Signing
// ---------------------------------------------------------------------------

/// The `sign` chunk payload (spec §7.1).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SignPayload {
    pub alg: String,
    pub revision: u32,
    /// The signed revision digest, base64. Informative: verifiers
    /// recompute it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    pub public_key: String,
    pub signature: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
}

#[cfg(feature = "write")]
const MAX_LABEL: usize = 1024;

/// Signs the latest revision of `bytes` and returns the file with a new
/// revision that adds the signature. `time` is an RFC 3339 timestamp
/// (see [`now_rfc3339`]); it is the signer's own claim, not a trusted
/// timestamp.
#[cfg(feature = "write")]
pub fn sign(
    bytes: Vec<u8>,
    key: &SecretKey,
    signer: Option<&str>,
    time: Option<&str>,
) -> Result<Vec<u8>> {
    use ed25519_dalek::Signer;
    let file = TmoFile::parse(bytes)?;
    file.verify_all()?;
    let latest = file.latest().clone();
    let digest = revision_digest(&file, &latest)?;
    let signer_s = signer.unwrap_or_default();
    let time_s = time.unwrap_or_default();
    if signer_s.len() > MAX_LABEL || time_s.len() > MAX_LABEL {
        return Err(TrustError::BadKey("signer name or time is too long".into()));
    }
    let msg = signed_message(latest.number, &digest, time_s, signer_s);
    let sig = key.0.sign(&msg);
    let payload = SignPayload {
        alg: "ed25519".into(),
        revision: latest.number,
        digest: Some(B64.encode(digest)),
        public_key: key.public().to_base64(),
        signature: B64.encode(sig.to_bytes()),
        signer: signer.map(str::to_owned),
        time: time.map(str::to_owned),
    };
    let json =
        serde_json::to_vec_pretty(&payload).map_err(|e| TrustError::BadKey(e.to_string()))?;
    let id = latest
        .entries
        .iter()
        .filter(|e| e.ty == ChunkType::SIGN)
        .map(|e| e.id + 1)
        .max()
        .unwrap_or(1);
    let mut w = Writer::update(file.into_bytes())?;
    w.add_chunk(ChunkType::SIGN, id, &json, Encoding::Stored)?;
    Ok(w.finish()?)
}

/// The current time as `YYYY-MM-DDTHH:MM:SSZ`.
#[cfg(feature = "write")]
pub fn now_rfc3339() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()) as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

// ---------------------------------------------------------------------------
// Verifying
// ---------------------------------------------------------------------------

/// What verification found for one signature.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "reason")]
pub enum Status {
    /// The signature is valid and covers the document as it is now.
    Valid,
    /// The signature is valid for the revision it signed, but chunks were
    /// added, changed or removed afterwards (see `changes`).
    ModifiedAfterSigning,
    /// The signature does not verify, or is malformed.
    Invalid(String),
}

/// A chunk that differs between the signed revision and the latest one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Change {
    /// `added`, `changed` or `removed`.
    pub kind: &'static str,
    pub chunk: String,
    pub id: u32,
}

/// One signature found in the file.
#[derive(Clone, Debug, Serialize)]
pub struct SignatureReport {
    pub status: Status,
    /// The name in the signature. Anyone can write any name: trust comes
    /// from the key, so compare the fingerprint.
    pub signer: Option<String>,
    /// When the signer says they signed (not a trusted timestamp).
    pub time: Option<String>,
    pub public_key: Option<String>,
    pub fingerprint: Option<String>,
    /// The revision the signature covers.
    pub revision: u32,
    /// Differences between that revision and the latest one.
    pub changes: Vec<Change>,
    /// The signature chunk was left out of a later revision.
    pub removed: bool,
}

/// Verifies every signature the file has ever held.
pub fn verify(file: &TmoFile) -> Result<Vec<SignatureReport>> {
    let revisions = file.revisions()?;
    let latest = file.latest();
    let latest_hashes = chunk_hashes(file, latest)?;
    let latest_digest = digest_of(latest, &latest_hashes);
    let current: HashSet<u64> = latest
        .entries
        .iter()
        .filter(|e| e.ty == ChunkType::SIGN)
        .map(|e| e.offset)
        .collect();

    // Every distinct `sign` chunk across revisions, oldest first.
    let mut seen = HashSet::new();
    let mut signs: Vec<&ChunkEntry> = Vec::new();
    for rev in revisions.iter().rev() {
        for e in &rev.entries {
            if e.ty == ChunkType::SIGN && seen.insert(e.offset) {
                signs.push(e);
            }
        }
    }

    let mut out = Vec::new();
    for e in signs {
        let removed = !current.contains(&e.offset);
        let mut report = SignatureReport {
            status: Status::Invalid(String::new()),
            signer: None,
            time: None,
            public_key: None,
            fingerprint: None,
            revision: 0,
            changes: Vec::new(),
            removed,
        };
        let payload: SignPayload =
            match file.decode(e).map_err(TrustError::from).and_then(|b| {
                serde_json::from_slice(&b).map_err(|e| TrustError::BadKey(e.to_string()))
            }) {
                Ok(p) => p,
                Err(err) => {
                    report.status = Status::Invalid(format!("unreadable signature: {err}"));
                    out.push(report);
                    continue;
                }
            };
        report.signer = payload.signer.clone();
        report.time = payload.time.clone();
        report.revision = payload.revision;
        report.public_key = Some(payload.public_key.clone());
        report.status = check(file, &revisions, &payload, &mut report);
        if report.status == Status::Valid {
            let signed_rev = revisions.iter().find(|r| r.number == payload.revision);
            if let Some(rev) = signed_rev {
                let hashes = chunk_hashes(file, rev)?;
                if digest_of(rev, &hashes) != latest_digest {
                    report.status = Status::ModifiedAfterSigning;
                    report.changes = diff(&hashes, &latest_hashes);
                }
            }
        }
        out.push(report);
    }
    Ok(out)
}

fn check(
    file: &TmoFile,
    revisions: &[Revision],
    p: &SignPayload,
    report: &mut SignatureReport,
) -> Status {
    if p.alg != "ed25519" {
        return Status::Invalid(format!("unknown algorithm `{}`", p.alg));
    }
    let key = match PublicKey::from_base64(&p.public_key) {
        Ok(k) => k,
        Err(e) => return Status::Invalid(e.to_string()),
    };
    report.fingerprint = Some(key.fingerprint());
    let Some(rev) = revisions.iter().find(|r| r.number == p.revision) else {
        return Status::Invalid(format!("revision {} is not in the file", p.revision));
    };
    let digest = match revision_digest(file, rev) {
        Ok(d) => d,
        Err(e) => return Status::Invalid(e.to_string()),
    };
    let sig = match B64
        .decode(&p.signature)
        .ok()
        .and_then(|b| <[u8; 64]>::try_from(b).ok())
    {
        Some(b) => Signature::from_bytes(&b),
        None => return Status::Invalid("malformed signature".into()),
    };
    let msg = signed_message(
        p.revision,
        &digest,
        p.time.as_deref().unwrap_or_default(),
        p.signer.as_deref().unwrap_or_default(),
    );
    match key.0.verify(&msg, &sig) {
        Ok(()) => Status::Valid,
        Err(_) => Status::Invalid("the signature does not match the document".into()),
    }
}

fn diff(
    old: &BTreeMap<(ChunkType, u32), [u8; 32]>,
    new: &BTreeMap<(ChunkType, u32), [u8; 32]>,
) -> Vec<Change> {
    let mut out = Vec::new();
    for (k, h) in new {
        match old.get(k) {
            None => out.push(("added", k)),
            Some(o) if o != h => out.push(("changed", k)),
            _ => {}
        }
    }
    for k in old.keys().filter(|k| !new.contains_key(*k)) {
        out.push(("removed", k));
    }
    out.into_iter()
        .map(|(kind, (ty, id))| Change {
            kind,
            chunk: ty.as_str().to_owned(),
            id: *id,
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Encryption
// ---------------------------------------------------------------------------

/// Argon2id cost. The defaults (64 MiB, 3 passes) take about a second.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KdfParams {
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
}

impl Default for KdfParams {
    fn default() -> Self {
        KdfParams {
            m_kib: 64 * 1024,
            t: 3,
            p: 1,
        }
    }
}

/// Limits a reader enforces, so a hostile file cannot demand huge memory
/// or time (spec §5).
const MAX_M_KIB: u32 = 512 * 1024;
const MAX_T: u32 = 16;
const MAX_P: u32 = 8;

/// The `LOCK` chunk payload (spec §7.2).
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Lock {
    alg: String,
    recipients: Vec<Recipient>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Recipient {
    #[serde(rename = "type")]
    kind: String,
    kdf: String,
    salt: String,
    #[serde(flatten)]
    params: KdfParams,
    /// 12-byte nonce followed by the AES-256-GCM encrypted content key.
    wrapped_key: String,
}

const CHUNK_AAD: &[u8] = b"TMO chunk v1\0";
const KEY_AAD: &[u8] = b"TMO key v1\0";

fn chunk_aad(ty: ChunkType, id: u32, encoding: Encoding, raw_len: u64) -> Vec<u8> {
    let mut a = CHUNK_AAD.to_vec();
    a.extend_from_slice(&ty.as_bytes());
    a.extend_from_slice(&id.to_le_bytes());
    a.extend_from_slice(&encoding.to_u16().to_le_bytes());
    a.extend_from_slice(&raw_len.to_le_bytes());
    a
}

/// Binds the wrapped key to the exact list of encrypted chunks.
fn key_aad(entries: &[ChunkEntry]) -> Vec<u8> {
    let mut list: Vec<_> = entries
        .iter()
        .filter(|e| e.is_encrypted())
        .map(|e| (e.ty, e.id, e.encoding.to_u16(), e.raw_len))
        .collect();
    list.sort();
    let mut h = Sha256::new();
    h.update((list.len() as u32).to_le_bytes());
    for (ty, id, enc, raw) in list {
        h.update(ty.as_bytes());
        h.update(id.to_le_bytes());
        h.update(enc.to_le_bytes());
        h.update(raw.to_le_bytes());
    }
    let mut a = KEY_AAD.to_vec();
    a.extend_from_slice(&h.finalize());
    a
}

fn derive(password: &str, salt: &[u8], p: KdfParams) -> Result<Zeroizing<[u8; 32]>> {
    if p.m_kib > MAX_M_KIB || p.t > MAX_T || p.p > MAX_P || p.p == 0 || p.t == 0 {
        return Err(TrustError::BadLock("Argon2 parameters out of range".into()));
    }
    let params = argon2::Params::new(p.m_kib, p.t, p.p, Some(32))
        .map_err(|e| TrustError::BadLock(e.to_string()))?;
    let argon = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; 32]);
    argon
        .hash_password_into(password.as_bytes(), salt, &mut *key)
        .map_err(|e| TrustError::BadLock(e.to_string()))?;
    Ok(key)
}

#[cfg(feature = "write")]
fn seal(key: &[u8; 32], nonce: &[u8; 12], msg: &[u8], aad: &[u8]) -> Vec<u8> {
    let cipher = Aes256Gcm::new(key.into());
    let ct = cipher
        .encrypt(Nonce::from_slice(nonce), Payload { msg, aad })
        // Only fails for inputs over 64 GiB, which chunks never reach.
        .expect("AES-GCM encryption");
    let mut out = Vec::with_capacity(12 + ct.len());
    out.extend_from_slice(nonce);
    out.extend_from_slice(&ct);
    out
}

fn open(key: &[u8; 32], sealed: &[u8], aad: &[u8]) -> Option<Vec<u8>> {
    if sealed.len() < 12 + 16 {
        return None;
    }
    let cipher = Aes256Gcm::new(key.into());
    cipher
        .decrypt(
            Nonce::from_slice(&sealed[..12]),
            Payload {
                msg: &sealed[12..],
                aad,
            },
        )
        .ok()
}

/// Whether any revision of the file carries a signature, valid or not.
pub fn has_signatures(file: &TmoFile) -> bool {
    file.revisions().is_ok_and(|revs| {
        revs.iter()
            .any(|r| r.entries.iter().any(|e| e.ty == ChunkType::SIGN))
    })
}

/// The file to hand on to someone else, such as inside an exported PDF.
/// A signed file is kept whole, since its signatures need the revisions
/// they cover. Otherwise only the latest revision is kept, so a file,
/// answer or comment that was removed or replaced does not go along with
/// it in an earlier revision.
pub fn for_sharing(file: &TmoFile) -> Result<std::borrow::Cow<'_, [u8]>> {
    if has_signatures(file) || file.revisions()?.len() < 2 {
        return Ok(std::borrow::Cow::Borrowed(file.bytes()));
    }
    Ok(std::borrow::Cow::Owned(Writer::compact(file)?))
}

/// Whether the latest revision is encrypted (has a `LOCK` chunk).
pub fn is_encrypted(file: &TmoFile) -> bool {
    file.has(ChunkType::LOCK, 0)
}

/// Encrypts the latest revision with a password. The result is a new file
/// with one revision: history and signatures are dropped (sign again after
/// encrypting; signatures of an encrypted file verify without the
/// password).
#[cfg(feature = "write")]
pub fn encrypt(file: &TmoFile, password: &str, params: KdfParams) -> Result<Vec<u8>> {
    if is_encrypted(file) {
        return Err(TrustError::AlreadyEncrypted);
    }
    file.verify_all()?;
    let mut cek = Zeroizing::new([0u8; 32]);
    random(&mut *cek)?;
    let mut w = Writer::new();
    let mut new_entries = Vec::new();
    for e in &file.latest().entries {
        if e.ty == ChunkType::SIGN {
            continue;
        }
        let stored = file.stored(e)?;
        let mut nonce = [0u8; 12];
        random(&mut nonce)?;
        let sealed = seal(
            &cek,
            &nonce,
            stored,
            &chunk_aad(e.ty, e.id, e.encoding, e.raw_len),
        );
        w.add_stored_chunk(e.ty, e.id, &sealed, e.encoding, FLAG_ENCRYPTED, e.raw_len)?;
        new_entries.push(ChunkEntry {
            flags: FLAG_ENCRYPTED,
            ..e.clone()
        });
    }
    let mut salt = [0u8; 16];
    random(&mut salt)?;
    let kek = derive(password, &salt, params)?;
    let mut nonce = [0u8; 12];
    random(&mut nonce)?;
    let wrapped = seal(&kek, &nonce, &*cek, &key_aad(&new_entries));
    let lock = Lock {
        alg: "aes-256-gcm".into(),
        recipients: vec![Recipient {
            kind: "password".into(),
            kdf: "argon2id".into(),
            salt: B64.encode(salt),
            params,
            wrapped_key: B64.encode(wrapped),
        }],
    };
    let json = serde_json::to_vec_pretty(&lock).map_err(|e| TrustError::BadLock(e.to_string()))?;
    w.add_chunk(ChunkType::LOCK, 0, &json, Encoding::Stored)?;
    Ok(w.finish()?)
}

/// The key derivation settings of an encrypted file's password, so it can
/// be locked again just as strongly.
pub fn kdf_params(file: &TmoFile) -> Result<KdfParams> {
    let lock_entry = file
        .entry(ChunkType::LOCK, 0)
        .ok_or(TrustError::NotEncrypted)?;
    let lock: Lock = serde_json::from_slice(&file.decode(lock_entry)?)
        .map_err(|e| TrustError::BadLock(e.to_string()))?;
    lock.recipients
        .iter()
        .find(|r| r.kind == "password" && r.kdf == "argon2id")
        .map(|r| r.params)
        .ok_or_else(|| TrustError::BadLock("no password recipient".into()))
}

/// Decrypts the latest revision and returns a plain file with one
/// revision. Signatures are dropped: check them with [`verify`] on the
/// encrypted file first.
pub fn decrypt(file: &TmoFile, password: &str) -> Result<Vec<u8>> {
    let lock_entry = file
        .entry(ChunkType::LOCK, 0)
        .ok_or(TrustError::NotEncrypted)?;
    let lock: Lock = serde_json::from_slice(&file.decode(lock_entry)?)
        .map_err(|e| TrustError::BadLock(e.to_string()))?;
    if lock.alg != "aes-256-gcm" {
        return Err(TrustError::BadLock(format!(
            "unknown algorithm `{}`",
            lock.alg
        )));
    }
    let entries = &file.latest().entries;
    for e in entries {
        if !e.is_encrypted() && e.ty != ChunkType::LOCK && e.ty != ChunkType::SIGN {
            return Err(TrustError::PlainChunk(e.ty, e.id));
        }
    }
    let aad = key_aad(entries);
    let mut cek = None;
    for r in &lock.recipients {
        if r.kind != "password" || r.kdf != "argon2id" {
            continue;
        }
        let salt = B64
            .decode(&r.salt)
            .map_err(|e| TrustError::BadLock(e.to_string()))?;
        let wrapped = B64
            .decode(&r.wrapped_key)
            .map_err(|e| TrustError::BadLock(e.to_string()))?;
        let kek = derive(password, &salt, r.params)?;
        if let Some(k) = open(&kek, &wrapped, &aad) {
            let k = Zeroizing::new(k);
            let k: [u8; 32] = k
                .as_slice()
                .try_into()
                .map_err(|_| TrustError::BadLock("content key is not 32 bytes".into()))?;
            cek = Some(Zeroizing::new(k));
            break;
        }
    }
    let cek = cek.ok_or(TrustError::WrongPassword)?;

    let mut w = Writer::new();
    for e in entries {
        if e.ty == ChunkType::LOCK || e.ty == ChunkType::SIGN {
            continue;
        }
        let sealed = file.stored(e)?;
        let stored = open(&cek, sealed, &chunk_aad(e.ty, e.id, e.encoding, e.raw_len))
            .ok_or(TrustError::BadChunk(e.ty, e.id))?;
        // Check that it decodes to the promised length before keeping it.
        TmoFile::decode_stored(&stored, e)?;
        w.add_stored_chunk(e.ty, e.id, &stored, e.encoding, 0, e.raw_len)?;
    }
    Ok(w.finish()?)
}
