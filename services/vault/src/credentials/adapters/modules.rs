//! The port of credentials to the keys module, through its public interface.

use crate::ids::ProjectId;
use crate::keys::{Keys, KeysError, Sealing};

use super::super::domain::Envelope;
use super::super::ports::{OpenError, Opener};

impl Opener for Keys {
    async fn open(
        &self,
        project: &ProjectId,
        envelope: &Envelope,
        info: &[u8],
    ) -> Result<Vec<u8>, OpenError> {
        let sealing = Sealing {
            key: &envelope.key,
            enc: &envelope.enc,
            ciphertext: &envelope.ciphertext,
            info,
        };
        Keys::open(self, project, &sealing)
            .await
            .map_err(|error| match error {
                KeysError::OtherKey | KeysError::NotOpened => OpenError::NotOpened,
                other => OpenError::Failed(other.to_string()),
            })
    }
}
