//! How the command line talks to a platform's APIs through `link`: one exchange, the status it
//! expects, and the platform's own words when it answers anything else.

use link::{Answer, Link, Outgoing};
use serde::Deserialize;
use serde::de::DeserializeOwned;

/// Why the platform did not give what was asked.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlatformError {
    #[error("the platform could not be reached: {0}")]
    Unreachable(String),
    #[error("{}", refused(*status, message))]
    Refused { status: u16, message: String },
    #[error("the platform's answer is not what its contract says: {0}")]
    Unexpected(String),
}

const UNAUTHORIZED: u16 = 401;

fn refused(status: u16, message: &str) -> String {
    if status == UNAUTHORIZED {
        format!("the platform refused the credential ({status}): {message}")
    } else {
        format!("the platform refused ({status}): {message}")
    }
}

/// The platform API's error body.
#[derive(Deserialize)]
struct ErrorBody {
    error: String,
}

/// One request; the answer when its status is `expected`.
pub struct Request<'a> {
    pub method: &'a str,
    pub path: &'a str,
    pub bearer: &'a str,
    pub body: Option<Vec<u8>>,
    pub expected: u16,
}

pub async fn exchange(link: &Link, request: Request<'_>) -> Result<Answer, PlatformError> {
    let outgoing = Outgoing {
        method: request.method,
        path: request.path,
        bearer: Some(request.bearer),
        body: request.body,
    };
    let answer = link
        .send(outgoing)
        .await
        .map_err(|error| PlatformError::Unreachable(error.to_string()))?;
    if answer.status == request.expected {
        return Ok(answer);
    }
    let message = answer.json::<ErrorBody>().map_or_else(
        |_| {
            String::from_utf8_lossy(&answer.body)
                .chars()
                .take(500)
                .collect()
        },
        |body| body.error,
    );
    Err(PlatformError::Refused {
        status: answer.status,
        message,
    })
}

/// The answer's body read as `T`.
pub fn read<T: DeserializeOwned>(answer: &Answer) -> Result<T, PlatformError> {
    answer
        .json()
        .map_err(|error| PlatformError::Unexpected(error.to_string()))
}

/// JSON of a request body.
pub fn json(body: &impl serde::Serialize) -> Result<Vec<u8>, PlatformError> {
    serde_json::to_vec(body).map_err(|error| PlatformError::Unexpected(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_credential_says_so() {
        let refused = PlatformError::Refused {
            status: 401,
            message: "no valid deploy credential".to_owned(),
        };
        assert_eq!(
            refused.to_string(),
            "the platform refused the credential (401): no valid deploy credential"
        );
    }
}
