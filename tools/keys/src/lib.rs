//! An installation's trust, made once: its authority, a certificate for each server's name that
//! authority signed, the Ed25519 key `conductor` signs requests with, and the engine's own Ed25519
//! key, which signs its client assertions at the team issuer. The authority's private key is never
//! written, so once the servers' certificates are signed it can sign no other.

use std::fs;
use std::io::Write as _;
use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use rcgen::{
    BasicConstraints, CertificateParams, DnType, ExtendedKeyUsagePurpose, IsCa, Issuer, KeyPair,
    KeyUsagePurpose, PKCS_ECDSA_P256_SHA256, PKCS_ED25519, PublicKeyData as _, date_time_ymd,
};

/// The servers of an installation, each certified for its own name on the network alone.
pub const SERVERS: [&str; 5] = ["conductor", "egress", "vault", "postgres", "openbao"];
/// The authority's file, written last, so a folder that holds it holds the whole set.
pub const AUTHORITY_FILE: &str = "ca.pem";
/// `conductor`'s request key, as a line of `XOR_CONDUCTOR_TOKEN_KEYS_FILE`'s form.
pub const REQUEST_KEYS_FILE: &str = "request-keys";
/// Its public half, which `egress` and `vault` check requests with.
pub const REQUEST_PUBLIC_KEYS_FILE: &str = "request-public-keys";
/// The engine's own key, as the one line `XOR_CONDUCTOR_ENGINE_KEY_FILE` holds.
pub const ENGINE_KEY_FILE: &str = "engine-key";
/// Its public half, which the team issuer checks the engine's client assertions with.
pub const ENGINE_PUBLIC_KEY_FILE: &str = "engine-public-key";
/// How long the authority and every certificate last. A leaked key is replaced by a new set,
/// which a shorter life would not spare.
const YEARS: i32 = 10;
/// Every file is read by a unit's own user through a bind mount, in a folder only one
/// installation uses.
const MODE: u32 = 0o644;
/// The fixed start of the PKCS#8 v2 form (RFC 5958) aws-lc-rs makes Ed25519 keys in, before the
/// private key's 32 bytes, which the public key follows.
const PKCS8_V2: [u8; 16] = [
    0x30, 0x51, 0x02, 0x01, 0x01, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
];
/// The same start in PKCS#8 v1 (RFC 8410), the form platform tokens' keys take: a shorter
/// sequence, of version 0, which ends with the private key.
const PKCS8_V1: [u8; 16] = {
    let mut start = PKCS8_V2;
    start[1] = 0x2e;
    start[4] = 0x00;
    start
};
const ED25519_SEED_BYTES: usize = 32;
const SECONDS_PER_DAY: u64 = 86_400;

#[derive(Debug, thiserror::Error)]
pub enum KeysError {
    #[error("a key or a certificate could not be made: {0}")]
    Made(#[from] rcgen::Error),
    #[error("the folder could not be written: {0}")]
    Written(#[from] std::io::Error),
    #[error("the Ed25519 key is not in the PKCS#8 form aws-lc-rs makes")]
    Ed25519Form,
}

/// A server's certificate and its private key, each in PEM.
pub struct Issued {
    pub certificate: String,
    pub key: String,
}

/// An Ed25519 key's two halves, each a line in base64: the private one in PKCS#8 v1, the public
/// one as its `SubjectPublicKeyInfo` (RFC 8410).
pub struct Ed25519Key {
    pub private: String,
    pub public: String,
}

/// An installation's authority, an ECDSA P-256 key that lives only in memory.
pub struct Authority {
    issuer: Issuer<'static, KeyPair>,
    pem: String,
}

impl Authority {
    /// A new authority, valid from today for `YEARS`.
    ///
    /// # Errors
    ///
    /// When its key or its certificate cannot be made.
    pub fn new() -> Result<Self, KeysError> {
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?;
        let mut params = dated(CertificateParams::new(Vec::<String>::new())?);
        params
            .distinguished_name
            .push(DnType::CommonName, "Xor installation authority");
        params.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
        params.key_usages = vec![KeyUsagePurpose::KeyCertSign, KeyUsagePurpose::CrlSign];
        let pem = params.self_signed(&key)?.pem();
        Ok(Self {
            issuer: Issuer::new(params, key),
            pem,
        })
    }

    /// The authority's certificate, in PEM.
    #[must_use]
    pub fn pem(&self) -> &str {
        &self.pem
    }

    /// A certificate for the server `name` alone, with a new ECDSA P-256 key.
    ///
    /// # Errors
    ///
    /// When `name` is not a DNS name, or the key or the certificate cannot be made.
    pub fn issue(&self, name: &str) -> Result<Issued, KeysError> {
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?;
        let mut params = dated(CertificateParams::new(vec![name.to_owned()])?);
        params.distinguished_name.push(DnType::CommonName, name);
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        params.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
        params.use_authority_key_identifier_extension = true;
        Ok(Issued {
            certificate: params.signed_by(&key, &self.issuer)?.pem(),
            key: key.serialize_pem(),
        })
    }
}

/// A new Ed25519 key, as the request key and the engine's own key are, its private half in the
/// PKCS#8 v1 form `jsonwebtoken` reads.
///
/// # Errors
///
/// When the key cannot be made, or aws-lc-rs made it in another form than the one expected.
pub fn ed25519_key() -> Result<Ed25519Key, KeysError> {
    let made = KeyPair::generate_for(&PKCS_ED25519)?;
    let der = made.serialize_der();
    let seed = der
        .strip_prefix(&PKCS8_V2)
        .and_then(|rest| rest.get(..ED25519_SEED_BYTES))
        .ok_or(KeysError::Ed25519Form)?;
    let private = [PKCS8_V1.as_slice(), seed].concat();
    let read = KeyPair::try_from(private.as_slice())?;
    if read.public_key_raw() != made.public_key_raw() {
        return Err(KeysError::Ed25519Form);
    }
    Ok(Ed25519Key {
        private: STANDARD.encode(&private),
        public: STANDARD.encode(read.subject_public_key_info()),
    })
}

/// Writes a new set into `folder` unless it already holds one, and the engine's own key into a set
/// made before there was one: whether it wrote anything.
///
/// # Errors
///
/// When a key or a certificate cannot be made, or a file cannot be written.
pub fn write(folder: &Path) -> Result<bool, KeysError> {
    if folder.join(AUTHORITY_FILE).exists() {
        if folder.join(ENGINE_KEY_FILE).exists() {
            return Ok(false);
        }
        pair(folder, (ENGINE_KEY_FILE, ENGINE_PUBLIC_KEY_FILE))?;
        return Ok(true);
    }
    fs::create_dir_all(folder)?;
    let authority = Authority::new()?;
    certified(folder, &authority)?;
    pair(folder, (REQUEST_KEYS_FILE, REQUEST_PUBLIC_KEYS_FILE))?;
    pair(folder, (ENGINE_KEY_FILE, ENGINE_PUBLIC_KEY_FILE))?;
    written(&folder.join(AUTHORITY_FILE), authority.pem())?;
    Ok(true)
}

/// A new Ed25519 key in `folder`, each half one line, its public half first, so a folder that holds
/// the private one holds both.
fn pair(folder: &Path, (private, public): (&str, &str)) -> Result<(), KeysError> {
    let key = ed25519_key()?;
    written(&folder.join(public), &format!("{}\n", key.public))?;
    written(&folder.join(private), &format!("{}\n", key.private))?;
    Ok(())
}

/// Each server's certificate, which `authority` signed, and its key, in `folder`.
fn certified(folder: &Path, authority: &Authority) -> Result<(), KeysError> {
    for server in SERVERS {
        let issued = authority.issue(server)?;
        written(&folder.join(format!("{server}.pem")), &issued.certificate)?;
        written(&folder.join(format!("{server}.key")), &issued.key)?;
    }
    Ok(())
}

/// `text` in `path`, replacing what a run stopped half-way left there.
fn written(path: &Path, text: &str) -> std::io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(MODE)
        .open(path)?;
    file.write_all(text.as_bytes())?;
    fs::set_permissions(path, fs::Permissions::from_mode(MODE))
}

/// `params` valid from today, UTC, for `YEARS`.
fn dated(mut params: CertificateParams) -> CertificateParams {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    let (year, month, day) = date(i64::try_from(seconds / SECONDS_PER_DAY).unwrap_or(0));
    params.not_before = date_time_ymd(year, month, day);
    params.not_after = date_time_ymd(year + YEARS, month, day.min(28));
    params
}

/// The civil date `days` after 1970-01-01, by Howard Hinnant's `civil_from_days`.
fn date(days: i64) -> (i32, u8, u8) {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let of_era = shifted.rem_euclid(146_097);
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (
        i32::try_from(year).unwrap_or(i32::MAX),
        u8::try_from(month).unwrap_or(1),
        u8::try_from(day).unwrap_or(1),
    )
}

#[cfg(test)]
mod tests;
