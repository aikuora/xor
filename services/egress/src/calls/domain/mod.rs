//! A call, the call that leaves in its place, built from its request's facts, its answer, how it
//! ended as the record keeps it, the credential that opens it, and striking that credential.

pub mod forms;
mod leaving;

use std::fmt;

pub use leaving::{Leaving, NotItsFacts, Recorded};

use protocol::{CallClaims, RequestClaims, RequestPurpose};

/// The request `conductor` signed for one exact call of a run when the run asked for the call,
/// once its signature checked: as it travels on, unchanged, to the record and to `vault`, and the
/// project and the call its claims name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub signed: String,
    pub project_id: String,
    pub call: CallClaims,
}

impl Request {
    /// The request `signed`, whose checked claims are `claims`, when they name a connector call.
    pub fn of(signed: &str, claims: RequestClaims) -> Option<Self> {
        match claims.purpose {
            RequestPurpose::Connector(call) => Some(Self {
                signed: signed.to_owned(),
                project_id: claims.project_id,
                call,
            }),
            RequestPurpose::Model(_) | RequestPurpose::OidcClient(_) => None,
        }
    }
}

/// A run's call: its request and the body its tool gave, or, once built, the body that leaves.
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

/// How a recorded call ended, which `conductor` saves as its run's step's answer: the external
/// system's answer, the credential struck from it, or not known, since the system could not be
/// reached or did not answer within a call's time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome<'a> {
    Answered(&'a Answer),
    Uncertain,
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

    /// The answer with every occurrence of the secret replaced, in each form an external system
    /// may echo it: raw, base64, percent-encoded, form-encoded, inside a Basic pair or an address.
    pub fn strike(&self, mut answer: Answer) -> Answer {
        for form in forms::forms(&self.0) {
            answer.body = answer.body.replace(&form, STRUCK);
        }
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

    /// A key with characters that every encoding writes differently.
    fn odd() -> Secret {
        Secret::new("s3cr3t/key+with space&more=".to_owned()).unwrap()
    }

    fn struck(body: &str) -> String {
        let answer = Answer {
            status: 400,
            body: body.to_owned(),
        };
        odd().strike(answer).body
    }

    #[test]
    fn strikes_the_base64_form_at_every_alignment() {
        for (echo, left) in [
            ("czNjcjN0L2tleSt3aXRoIHNwYWNlJm1vcmU9", "[credential]"),
            (
                "QmVhcmVyIHMzY3IzdC9rZXkrd2l0aCBzcGFjZSZtb3JlPQ==",
                "QmVhcmVyIH[credential]Q==",
            ),
            (
                "YWJzM2NyM3Qva2V5K3dpdGggc3BhY2UmbW9yZT0=",
                "YWJ[credential]0=",
            ),
        ] {
            assert_eq!(struck(echo), left);
        }
    }

    #[test]
    fn strikes_the_url_safe_base64_form() {
        let secret = Secret::new("key?>>~~~?>?/".to_owned()).unwrap();
        let answer = Answer {
            status: 200,
            body: "eGtleT8-Pn5-fj8-Py8=".to_owned(),
        };
        assert_eq!(secret.strike(answer).body, "eG[credential]8=");
    }

    #[test]
    fn strikes_a_basic_pair() {
        let body = struck("Authorization: Basic dXNlcjpzM2NyM3Qva2V5K3dpdGggc3BhY2UmbW9yZT0=");
        assert_eq!(body, "Authorization: Basic dXNlcjp[credential]0=");
    }

    #[test]
    fn strikes_it_raw_in_json_that_escapes_slashes() {
        assert_eq!(
            struck(r#"{"seen":"s3cr3t\/key+with space&more="}"#),
            r#"{"seen":"[credential]"}"#
        );
    }

    #[test]
    fn strikes_the_percent_encoded_form_in_either_case() {
        for echo in [
            "s3cr3t%2Fkey%2Bwith%20space%26more%3D",
            "s3cr3t%2fkey%2bwith%20space%26more%3d",
        ] {
            assert_eq!(struck(echo), STRUCK);
        }
    }

    #[test]
    fn strikes_the_form_encoded_form_in_either_case() {
        for echo in [
            "token=s3cr3t%2Fkey%2Bwith+space%26more%3D&next=1",
            "token=s3cr3t%2fkey%2bwith+space%26more%3d&next=1",
        ] {
            assert_eq!(struck(echo), "token=[credential]&next=1");
        }
    }

    #[test]
    fn strikes_it_inside_an_error_address() {
        assert_eq!(
            struck(
                r#"{"error":"no access at https://notes.test/v1?key=s3cr3t%2Fkey%2Bwith%20space%26more%3D#top"}"# // betterleaks:allow -- this test's made-up key
            ),
            r#"{"error":"no access at https://notes.test/v1?key=[credential]#top"}"#
        );
        assert_eq!(
            struck("see http://notes.test/s3cr3t/key+with space&more="),
            "see http://notes.test/[credential]"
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
