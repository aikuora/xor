//! The `Sealer` over the `hpke` crate, with the sealed format's suite, the one the platform's
//! credential store opens: base mode, DHKEM(X25519, HKDF-SHA256), HKDF-SHA256 and AES-128-GCM, with
//! no additional data, every byte string in unpadded base64url.

use ::hpke::aead::AesGcm128;
use ::hpke::kdf::HkdfSha256;
use ::hpke::kem::X25519HkdfSha256;
use ::hpke::{Deserializable, Kem, OpModeS, Serializable};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use protocol::{SEALED_FORMAT, Sealed};

use super::super::domain::ClientSecret;
use super::super::ports::{PortError, Sealer, Sealing};

type Suite = X25519HkdfSha256;

/// The suite has no additional data: the `info` binds what a secret is sealed for.
const AAD: &[u8] = &[];

pub struct HpkeSealer;

impl Sealer for HpkeSealer {
    fn seal(
        &self,
        sealing: &Sealing,
        info: &[u8],
        secret: &ClientSecret,
    ) -> Result<Sealed, PortError> {
        let refused = || PortError("the platform's public key is not an X25519 key".to_owned());
        let public = URL_SAFE_NO_PAD
            .decode(&sealing.public_key)
            .map_err(|_| refused())?;
        let public = <Suite as Kem>::PublicKey::from_bytes(&public).map_err(|_| refused())?;
        let (enc, ciphertext) = ::hpke::single_shot_seal::<AesGcm128, HkdfSha256, Suite>(
            &OpModeS::Base,
            &public,
            info,
            secret.expose(),
            AAD,
        )
        .map_err(|error| PortError(format!("sealing failed: {error}")))?;
        Ok(Sealed {
            format: SEALED_FORMAT,
            key: sealing.key.clone(),
            ticket: sealing.ticket.clone(),
            kind: None,
            enc: URL_SAFE_NO_PAD.encode(enc.to_bytes()),
            ciphertext: URL_SAFE_NO_PAD.encode(ciphertext),
        })
    }
}

#[cfg(test)]
mod tests {
    use ::hpke::OpModeR;
    use protocol::{Purpose, sealed_info};

    use super::*;

    const PROJECT: &str = "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01";
    const OTHER_PROJECT: &str = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";
    const ISSUER: &str = "https://accounts.acme.example";
    const KEY: &str = "00000000-0000-4000-8000-000000000001";
    const TICKET: &str = "9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c6b";
    const OTHER_TICKET: &str = "9e8d7c6b-5a4f-4e3d-8c2b-1a0f9e8d7c00";
    const SECRET: &str = "the-client-secret"; // betterleaks:allow -- a made-up secret of a test

    /// Opens as the platform's credential store does, with the same crate, suite and empty
    /// additional data, so bytes the sealer writes are bytes it opens.
    fn open(private: &<Suite as Kem>::PrivateKey, sealed: &Sealed, info: &[u8]) -> Option<Vec<u8>> {
        let enc = URL_SAFE_NO_PAD.decode(&sealed.enc).ok()?;
        let enc = <Suite as Kem>::EncappedKey::from_bytes(&enc).ok()?;
        let ciphertext = URL_SAFE_NO_PAD.decode(&sealed.ciphertext).ok()?;
        ::hpke::single_shot_open::<AesGcm128, HkdfSha256, Suite>(
            &OpModeR::Base,
            private,
            &enc,
            info,
            &ciphertext,
            AAD,
        )
        .ok()
    }

    fn sealing(public: &<Suite as Kem>::PublicKey) -> Sealing {
        Sealing {
            key: KEY.to_owned(),
            public_key: URL_SAFE_NO_PAD.encode(public.to_bytes()),
            ticket: TICKET.to_owned(),
        }
    }

    #[test]
    fn a_sealed_secret_opens_as_the_credential_store_opens_it_and_only_with_its_info() {
        let (private, public) = Suite::gen_keypair();
        let info = sealed_info(PROJECT, Purpose::OidcClient, ISSUER, None, TICKET);
        let secret = ClientSecret::parse(SECRET, ISSUER).unwrap();
        let sealed = HpkeSealer.seal(&sealing(&public), &info, &secret).unwrap();
        assert_eq!(
            (sealed.format, sealed.key.as_str(), sealed.ticket.as_str()),
            (SEALED_FORMAT, KEY, TICKET)
        );
        assert_eq!(
            open(&private, &sealed, &info).as_deref(),
            Some(SECRET.as_bytes())
        );
        for other in [
            sealed_info(OTHER_PROJECT, Purpose::OidcClient, ISSUER, None, TICKET),
            sealed_info(PROJECT, Purpose::Connector, ISSUER, None, TICKET),
            sealed_info(
                PROJECT,
                Purpose::OidcClient,
                "https://other.example",
                None,
                TICKET,
            ),
            sealed_info(PROJECT, Purpose::OidcClient, ISSUER, None, OTHER_TICKET),
        ] {
            assert_eq!(open(&private, &sealed, &other), None);
        }
        let (stranger, _) = Suite::gen_keypair();
        assert_eq!(open(&stranger, &sealed, &info), None);
    }

    #[test]
    fn a_sealed_secret_is_of_the_published_format() {
        let (_, public) = Suite::gen_keypair();
        let info = sealed_info(PROJECT, Purpose::OidcClient, ISSUER, None, TICKET);
        let secret = ClientSecret::parse(SECRET, ISSUER).unwrap();
        let sealed = HpkeSealer.seal(&sealing(&public), &info, &secret).unwrap();
        let format = schema::contracts().join("external/sealed.schema.json");
        let value = serde_json::to_value(&sealed).unwrap();
        let broken = schema::Schemas::default()
            .validate(&format, "#", &value)
            .unwrap();
        assert_eq!(broken, Vec::<String>::new());
        assert!(!value.to_string().contains(SECRET));
    }

    #[test]
    fn a_key_that_is_not_an_x25519_key_is_refused() {
        let secret = ClientSecret::parse(SECRET, ISSUER).unwrap();
        for public_key in ["", "not base64!", "AAAA"] {
            let sealing = Sealing {
                key: KEY.to_owned(),
                public_key: public_key.to_owned(),
                ticket: TICKET.to_owned(),
            };
            assert!(
                HpkeSealer.seal(&sealing, b"{}", &secret).is_err(),
                "{public_key}"
            );
        }
    }
}
