//! The requests conductor signs, with the first key of its request key file, for each call that
//! opens a credential: a run's connector call when the call route lets it out, a session's model
//! call, and a sign-in's code exchange. `egress` and `vault` act on nothing else, and the record
//! routes check each request again, so `egress` records only what conductor asked for.

use protocol::{Purpose, Refused, RequestClaims, RequestKeys, RequestPurpose, Unsigned};

use crate::ids::ProjectId;

/// conductor's request keys: the first signs, and each checks.
#[derive(Clone)]
pub struct Requests {
    keys: RequestKeys,
}

impl Requests {
    pub fn new(keys: RequestKeys) -> Self {
        Self { keys }
    }

    /// A new request for `project` and `purpose`, issued now.
    pub fn sign(&self, project: &ProjectId, purpose: RequestPurpose) -> Result<String, Unsigned> {
        self.keys
            .issue(&project.to_string(), purpose, protocol::unix_now())
    }

    /// The claims of `request`, when conductor signed it for `purpose` and it is within its time.
    pub fn check(&self, request: &str, purpose: Purpose) -> Result<RequestClaims, Refused> {
        self.keys
            .checkers()
            .check(request, purpose, protocol::unix_now())
    }
}

#[cfg(test)]
pub mod testing {
    //! Request keys made for one test, and requests signed with them whatever they name, as
    //! conductor would sign them, for the tests that play `egress`.

    use protocol::{
        ModelClaims, REQUEST_LIFETIME_SECONDS, RequestClaims, RequestKeys, RequestPurpose,
    };
    use serde_json::Value;

    use super::Requests;

    /// Requests signed with a key made for one test.
    pub fn requests() -> Requests {
        Requests::new(RequestKeys::read(&protocol::testing::key_line().unwrap()).unwrap())
    }

    /// The request issued now for `project_id` and `purpose`, signed by `requests`, whether or not
    /// they name anything conductor keeps.
    pub fn signed(requests: &Requests, project_id: &str, purpose: RequestPurpose) -> String {
        let now = protocol::unix_now();
        let claims = RequestClaims {
            jti: "8c2e5f4a-1b3d-4e6f-9a0b-2c3d4e5f6a7b".to_owned(),
            iat: now,
            exp: now + REQUEST_LIFETIME_SECONDS,
            project_id: project_id.to_owned(),
            purpose,
        };
        signed_claims(requests, &claims)
    }

    /// `claims` signed by `requests`, whatever their times.
    pub fn signed_claims(requests: &Requests, claims: &RequestClaims) -> String {
        requests.keys.sign(claims).unwrap()
    }

    /// The request for the model call `asked` names, its project, session, session step,
    /// provider and model, whatever their values.
    pub fn model_request(requests: &Requests, asked: &Value) -> String {
        let text = |name: &str| asked[name].as_str().unwrap().to_owned();
        let claims = ModelClaims {
            session_id: text("session_id"),
            session_step: text("session_step"),
            provider: serde_json::from_value(asked["provider"].clone()).unwrap(),
            model: text("model"),
        };
        signed(requests, &text("project_id"), RequestPurpose::Model(claims))
    }
}
