//! The master key in `OpenBao`'s Transit secrets engine, reached through `link` only at the address
//! the operator configures, with a token allowed only to encrypt and decrypt with that one key.
//! `OpenBao` records every use in its audit device.

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use link::{Answer, ClientError, Link, Outgoing};
use serde::{Deserialize, Serialize};

use super::super::domain::{PrivateKey, Wrapped};
use super::super::ports::{MasterKey, MasterKeyError};

/// The Transit key that is the master key.
const ENCRYPT: &str = "/v1/transit/encrypt/xor-master";
const DECRYPT: &str = "/v1/transit/decrypt/xor-master";
const DONE: u16 = 200;

#[derive(Clone)]
pub struct OpenBaoTransit {
    client: Link,
    token: Arc<str>,
}

impl OpenBaoTransit {
    /// `OpenBao` at `base`, such as `http://openbao:8200`, with `token`.
    pub fn new(base: &str, token: &str) -> Result<Self, ClientError> {
        Ok(Self {
            client: Link::new(base)?,
            token: token.into(),
        })
    }

    async fn post(&self, path: &str, body: &impl Serialize) -> Result<Answer, MasterKeyError> {
        let unavailable =
            |error: &dyn std::fmt::Display| MasterKeyError::Unavailable(error.to_string());
        let outgoing = Outgoing {
            method: "POST",
            path,
            bearer: Some(&self.token),
            body: Some(serde_json::to_vec(body).map_err(|error| unavailable(&error))?),
        };
        let answer = self
            .client
            .send(outgoing)
            .await
            .map_err(|error| unavailable(&error))?;
        if answer.status == DONE {
            Ok(answer)
        } else {
            Err(MasterKeyError::Refused(answer.status.to_string()))
        }
    }
}

#[derive(Serialize)]
struct Plaintext<'a> {
    plaintext: &'a str,
}

#[derive(Serialize, Deserialize)]
struct Ciphertext {
    ciphertext: String,
}

#[derive(Deserialize)]
struct Data<T> {
    data: T,
}

#[derive(Deserialize)]
struct Opened {
    plaintext: String,
}

impl MasterKey for OpenBaoTransit {
    async fn wrap(&self, private: &PrivateKey) -> Result<Wrapped, MasterKeyError> {
        let plaintext = STANDARD.encode(private.reveal());
        let answer = self
            .post(
                ENCRYPT,
                &Plaintext {
                    plaintext: &plaintext,
                },
            )
            .await?;
        let wrapped: Data<Ciphertext> = answer
            .json()
            .map_err(|error| MasterKeyError::Unavailable(error.to_string()))?;
        Ok(Wrapped(wrapped.data.ciphertext))
    }

    async fn unwrap(&self, wrapped: &Wrapped) -> Result<PrivateKey, MasterKeyError> {
        let body = Ciphertext {
            ciphertext: wrapped.0.clone(),
        };
        let answer = self.post(DECRYPT, &body).await?;
        let opened: Data<Opened> = answer
            .json()
            .map_err(|error| MasterKeyError::Unavailable(error.to_string()))?;
        let bytes = STANDARD
            .decode(opened.data.plaintext)
            .map_err(|error| MasterKeyError::Unavailable(error.to_string()))?;
        Ok(PrivateKey::new(bytes))
    }
}
