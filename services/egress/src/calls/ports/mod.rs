//! What sending a call needs: the record, the credential and the external system.

use std::future::Future;

use super::domain::{Answer, Call, Leaving, Outcome, Recorded, Request, Secret};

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
    /// Records the call before it leaves: the call as recorded, which is all that may leave; only
    /// `Ok` lets it leave.
    fn record(&self, call: &Call) -> impl Future<Output = Result<Recorded, PortError>> + Send;

    /// Records how the call of `request` recorded as `entry` ended, for the project its request
    /// names, as its run's step's answer; only `Ok` means `conductor` took it.
    fn outcome(
        &self,
        recorded: (&Request, i64),
        outcome: Outcome<'_>,
    ) -> impl Future<Output = Result<(), PortError>> + Send;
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
        call: &Leaving,
        secret: &Secret,
    ) -> impl Future<Output = Result<Answer, PortError>> + Send;
}
