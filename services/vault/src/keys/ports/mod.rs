//! What keys needs from outside: the master key in a key service, where project keys are kept, and
//! HPKE with the sealed format's suite.

use std::future::Future;

use crate::database::StoreError;
use crate::ids::ProjectId;

use super::domain::{PrivateKey, ProjectKey, PublicKey, Wrapped};

/// The key service did not wrap or unwrap.
#[derive(Debug, thiserror::Error)]
pub enum MasterKeyError {
    #[error("the key service cannot be reached: {0}")]
    Unavailable(String),
    #[error("the key service refused, answering {0}")]
    Refused(String),
}

/// The master key, which never leaves its key service; every use is the service's to log.
pub trait MasterKey: Sync {
    fn wrap(
        &self,
        private: &PrivateKey,
    ) -> impl Future<Output = Result<Wrapped, MasterKeyError>> + Send;

    fn unwrap(
        &self,
        wrapped: &Wrapped,
    ) -> impl Future<Output = Result<PrivateKey, MasterKeyError>> + Send;
}

pub trait KeyStore: Sync {
    /// The key of `project`, if it has one.
    fn key(
        &self,
        project: &ProjectId,
    ) -> impl Future<Output = Result<Option<ProjectKey>, StoreError>> + Send;

    /// Keeps `public` and `wrapped` as the key of `project` unless it has one; its key either
    /// way, so two first asks at once make one key.
    fn keep(
        &self,
        project: &ProjectId,
        public: &PublicKey,
        wrapped: &Wrapped,
    ) -> impl Future<Output = Result<ProjectKey, StoreError>> + Send;
}

/// HPKE in base mode with DHKEM(X25519, HKDF-SHA256), HKDF-SHA256 and AES-128-GCM.
pub trait Cipher: Sync {
    /// A fresh key pair from the operating system's random source.
    fn generate(&self) -> (PrivateKey, PublicKey);

    /// The plaintext `ciphertext` holds, when it was sealed for `private`'s public key with
    /// `info` and this `enc`; `None` otherwise.
    fn open(
        &self,
        private: &PrivateKey,
        enc: &[u8],
        ciphertext: &[u8],
        info: &[u8],
    ) -> Option<Vec<u8>>;
}
