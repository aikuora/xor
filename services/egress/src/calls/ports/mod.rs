//! What sending a call needs: the record, the credential and the external system.

use std::future::Future;

use super::domain::{Answer, Call, Request, Secret};

/// Why a port could not do its part.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PortError {
    /// It answered, and said no.
    #[error("refused: {0}")]
    Refused(String),
    /// It could not be reached, or its answer could not be read.
    #[error("unavailable: {0}")]
    Unavailable(String),
}

/// `conductor`'s record.
pub trait Recorder: Send + Sync {
    /// Records the call before it leaves; only `Ok` lets it leave.
    fn record(&self, call: &Call) -> impl Future<Output = Result<(), PortError>> + Send;
}

/// `vault`.
pub trait CredentialStore: Send + Sync {
    /// The credential of the request's connector.
    fn credential(
        &self,
        request: &Request,
    ) -> impl Future<Output = Result<Secret, PortError>> + Send;
}

/// The external systems, each reached through its connector's configured base URL.
pub trait ExternalSystem: Send + Sync {
    fn send(
        &self,
        call: &Call,
        secret: &Secret,
    ) -> impl Future<Output = Result<Answer, PortError>> + Send;
}
