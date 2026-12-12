//! A call, its answer, the credential that opens it, and striking that credential.

use std::fmt;

/// The request for one exact call, as `conductor` issued it with the run's work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub project_id: String,
    pub run_id: String,
    pub connector: String,
    pub method: String,
    pub path: String,
}

/// A run's call: its request and the body to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub request: Request,
    pub body: String,
}

/// The external system's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub status: u16,
    pub body: String,
}

/// What replaces the credential wherever it appears in an answer.
pub const STRUCK: &str = "[credential]";

/// A connector's credential, which never shows itself in a debug form.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    /// A secret is never empty, so striking it always means something.
    pub fn new(secret: String) -> Option<Self> {
        (!secret.is_empty()).then_some(Self(secret))
    }

    /// The secret itself, for the one header that carries it to the external system.
    pub fn reveal(&self) -> &str {
        &self.0
    }

    /// The answer with every occurrence of the secret replaced.
    pub fn strike(&self, mut answer: Answer) -> Answer {
        answer.body = answer.body.replace(&self.0, STRUCK);
        answer
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Secret(hidden)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secret() -> Secret {
        Secret::new("a-key".to_owned()).unwrap()
    }

    #[test]
    fn strikes_every_raw_occurrence() {
        let answer = Answer {
            status: 201,
            body: r#"{"seen":"Bearer a-key","again":"a-keya-key"}"#.to_owned(),
        };
        let struck = secret().strike(answer);
        assert_eq!(struck.status, 201);
        assert_eq!(
            struck.body,
            r#"{"seen":"Bearer [credential]","again":"[credential][credential]"}"#
        );
    }

    #[test]
    fn leaves_an_answer_without_it_unchanged() {
        let answer = Answer {
            status: 200,
            body: "nothing to strike".to_owned(),
        };
        assert_eq!(secret().strike(answer.clone()), answer);
    }

    #[test]
    fn hides_itself_and_is_never_empty() {
        assert_eq!(format!("{:?}", secret()), "Secret(hidden)");
        assert!(Secret::new(String::new()).is_none());
    }
}
