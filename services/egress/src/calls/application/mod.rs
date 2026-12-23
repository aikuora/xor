//! Sending a run's call: record it, build it only from the call as recorded, open its credential,
//! send it, strike the credential, and have how it ended recorded as its run's step's answer
//! before answering.

use protocol::{Purpose, RequestCheckers};

use super::domain::{Answer, Call, NotItsFacts, Outcome, Request};
use super::ports::{CredentialStore, ExternalSystem, PortError, Recorder};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SendError {
    /// The request is not one `conductor` signed for a connector call, within its time; nothing
    /// was recorded or sent.
    #[error("refused: not a request conductor signed for this call")]
    NotSigned,
    /// The tool's body is not facts each written one way, and nothing was recorded or sent; or it
    /// is not exactly the facts `conductor` recorded, and nothing was sent.
    #[error(transparent)]
    NotItsFacts(NotItsFacts),
    /// `conductor` refused the call or could not be asked; nothing left.
    #[error("not recorded")]
    NotRecorded,
    /// `vault` gave no credential; the call was recorded but nothing left.
    #[error("no credential for the connector")]
    NoCredential,
    /// The external system could not be reached, answered too much or not in time; the call is
    /// recorded as uncertain.
    #[error("the external system could not be reached")]
    Unreachable,
    /// The external system answered, and `conductor` did not take the answer as the call's
    /// outcome, so the run is not given it.
    #[error("the answer could not be recorded")]
    NotTaken,
}

/// The ports sending needs, apart so the use case takes them as one, with the keys requests are
/// checked with.
pub struct Ports<R, C, E> {
    pub requests: RequestCheckers,
    pub recorder: R,
    pub credentials: C,
    pub external: E,
}

/// Sends the call of `request` with the tool's `body`, once the request checks, at `now`, as one
/// `conductor` signed for a connector call, and only as `conductor` recorded it: its method, its
/// path and its facts, once the body holds exactly those facts. Answers with the credential struck
/// only once `conductor` took that answer as the call's outcome. A call the external system did not
/// answer is reported uncertain, so it is never sent again.
pub async fn send_call<R: Recorder, C: CredentialStore, E: ExternalSystem>(
    ports: &Ports<R, C, E>,
    (request, body): (&str, String),
    now: i64,
) -> Result<Answer, SendError> {
    let request = (ports.requests.check(request, Purpose::Connector, now).ok())
        .and_then(|claims| Request::of(request, claims))
        .ok_or(SendError::NotSigned)?;
    let call = Call { request, body };
    let facts = call.facts().map_err(SendError::NotItsFacts)?;
    let recorded = ports
        .recorder
        .record(&call)
        .await
        .map_err(|_: PortError| SendError::NotRecorded)?;
    let entry = (&call.request, recorded.entry);
    // Refused here, it leaves the call sent with no answer, which its run never sends again.
    let leaving = &call
        .leaving(&facts, recorded)
        .map_err(SendError::NotItsFacts)?;
    let secret = ports
        .credentials
        .credential(&leaving.request)
        .await
        .map_err(|_| SendError::NoCredential)?;
    let Ok(answer) = ports.external.send(leaving, &secret).await else {
        // Not taken, it leaves the call sent with no answer, which its run never sends again.
        let _uncertain = ports.recorder.outcome(entry, Outcome::Uncertain).await;
        return Err(SendError::Unreachable);
    };
    let answer = secret.strike(answer);
    ports
        .recorder
        .outcome(entry, Outcome::Answered(&answer))
        .await
        .map_err(|_| SendError::NotTaken)?;
    Ok(answer)
}

#[cfg(test)]
mod tests;
