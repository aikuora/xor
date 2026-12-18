//! HPKE with the sealed format's suite, computed by the `hpke` crate: base mode, DHKEM(X25519,
//! HKDF-SHA256), HKDF-SHA256 and AES-128-GCM, with no additional data.

use ::hpke::aead::AesGcm128;
use ::hpke::kdf::HkdfSha256;
use ::hpke::kem::X25519HkdfSha256;
use ::hpke::{Deserializable, Kem, OpModeR, Serializable};

use super::super::domain::{PrivateKey, PublicKey};
use super::super::ports::Cipher;

type Suite = X25519HkdfSha256;

/// The suite has no additional data: the `info` binds what a credential is sealed for.
const AAD: &[u8] = &[];

pub struct Hpke;

impl Cipher for Hpke {
    fn generate(&self) -> (PrivateKey, PublicKey) {
        let (private, public) = Suite::gen_keypair();
        (
            PrivateKey::new(private.to_bytes().to_vec()),
            PublicKey::new(public.to_bytes().into()),
        )
    }

    fn open(
        &self,
        private: &PrivateKey,
        enc: &[u8],
        ciphertext: &[u8],
        info: &[u8],
    ) -> Option<Vec<u8>> {
        let private = <Suite as Kem>::PrivateKey::from_bytes(private.reveal()).ok()?;
        let enc = <Suite as Kem>::EncappedKey::from_bytes(enc).ok()?;
        ::hpke::single_shot_open::<AesGcm128, HkdfSha256, Suite>(
            &OpModeR::Base,
            &private,
            &enc,
            info,
            ciphertext,
            AAD,
        )
        .ok()
    }
}

/// Seals `plaintext` for `public` with `info`, as a sealer does: HPKE's encapsulated key and the
/// ciphertext.
#[cfg(test)]
pub fn seal(public: &[u8], info: &[u8], plaintext: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let public = <Suite as Kem>::PublicKey::from_bytes(public).unwrap();
    let (enc, ciphertext) = ::hpke::single_shot_seal::<AesGcm128, HkdfSha256, Suite>(
        &::hpke::OpModeS::Base,
        &public,
        info,
        plaintext,
        AAD,
    )
    .unwrap();
    (enc.to_bytes().to_vec(), ciphertext)
}

#[cfg(test)]
mod tests {
    use super::*;

    const INFO: &[u8] = br#"{"format":1,"name":"notes"}"#;

    #[test]
    fn sealed_bytes_open_with_their_key_and_info() {
        let (private, public) = Hpke.generate();
        let (enc, ciphertext) = seal(public.as_bytes(), INFO, b"a-key");
        assert_eq!(enc.len(), 32);
        assert_eq!(
            Hpke.open(&private, &enc, &ciphertext, INFO).as_deref(),
            Some(&b"a-key"[..])
        );
    }

    #[test]
    fn sealed_bytes_do_not_open_with_another_info_key_or_enc() {
        let (private, public) = Hpke.generate();
        let (other, _) = Hpke.generate();
        let (enc, ciphertext) = seal(public.as_bytes(), INFO, b"a-key");
        assert!(Hpke.open(&private, &enc, &ciphertext, b"{}").is_none());
        assert!(Hpke.open(&other, &enc, &ciphertext, INFO).is_none());
        assert!(Hpke.open(&private, &enc[1..], &ciphertext, INFO).is_none());
        let mut altered = ciphertext;
        altered[0] ^= 1;
        assert!(Hpke.open(&private, &enc, &altered, INFO).is_none());
    }
}
