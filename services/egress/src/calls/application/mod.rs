//! Sending a run's call: record it, open its credential, send it, strike the credential.

use super::domain::{Answer, Call};
use super::ports::{CredentialStore, ExternalSystem, PortError, Recorder};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SendError {
    /// `conductor` refused the call or could not be asked; nothing left.
    #[error("not recorded")]
    NotRecorded,
    /// `vault` gave no credential; the call was recorded but nothing left.
    #[error("no credential for the connector")]
    NoCredential,
    /// The external system could not be reached or answered too much.
    #[error("the external system could not be reached")]
    Unreachable,
}

/// The ports sending needs, apart so the use case takes them as one.
pub struct Ports<R, C, E> {
    pub recorder: R,
    pub credentials: C,
    pub external: E,
}

/// Sends `call` only once `conductor` recorded it, and answers with the credential struck.
pub async fn send_call<R: Recorder, C: CredentialStore, E: ExternalSystem>(
    ports: &Ports<R, C, E>,
    call: &Call,
) -> Result<Answer, SendError> {
    ports
        .recorder
        .record(call)
        .await
        .map_err(|_: PortError| SendError::NotRecorded)?;
    let secret = ports
        .credentials
        .credential(&call.request)
        .await
        .map_err(|_| SendError::NoCredential)?;
    let answer = ports
        .external
        .send(call, &secret)
        .await
        .map_err(|_| SendError::Unreachable)?;
    Ok(secret.strike(answer))
}

#[cfg(test)]
mod tests;
