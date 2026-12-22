//! The wire types of a run's calls in the work contract: `sandbox` asks `conductor` before each
//! call of a run, naming its sequence, and gets the request to carry to `egress`, or why the call
//! may not leave.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa::openapi::schema::Object;

use super::{Request, one_of, request_example};

/// The longest endpoint a call names, `<connector>.<endpoint>`: two names of 64 characters.
pub const CALL_ENDPOINT_MAX_CHARS: usize = 129;
/// The longest body a call sends, in characters, as `Call` declares it.
pub const CALL_BODY_MAX_CHARS: usize = 65_536;
/// Why `conductor` refuses a run's call: the run is not running; the tool does not use the
/// endpoint; no Grant that applies allows it; its connector has no live credential; it is not the
/// run's next call; the run made every call it may; or it would be the run's second write.
pub const CALL_REFUSALS: [&str; 7] = [
    "not_running",
    "not_used",
    "no_grant",
    "credential_revoked",
    "out_of_sequence",
    "too_many_calls",
    "second_write",
];
const DECISIONS: [&str; 2] = ["send", "refused"];

fn decisions() -> Object {
    one_of(&DECISIONS)
}

fn refusals() -> Object {
    one_of(&CALL_REFUSALS)
}

/// A call a run's tool asks to make: its sequence within the run, the endpoint as
/// `<connector>.<endpoint>`, and the body it would send.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(json!({"sequence": 1, "endpoint": "notes.create", "body": "{\"text\":\"hello\"}"})))]
pub struct AskedCall {
    #[schema(minimum = 1)]
    pub sequence: u32,
    #[schema(min_length = 1, max_length = 129)]
    pub endpoint: String,
    #[schema(max_length = 65536)]
    pub body: String,
}

/// What `conductor` decided about an asked call: `send`, with the request to carry to `egress`, or
/// `refused`, with why. Exactly one of `request` and `reason` is present.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
#[schema(examples(
    json!({"decision": "send", "request": request_example()}),
    json!({"decision": "refused", "reason": "second_write"})
))]
pub struct CallDecision {
    #[schema(schema_with = decisions)]
    pub decision: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request: Option<Request>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(schema_with = refusals)]
    pub reason: Option<String>,
}

impl CallDecision {
    /// The call may leave with `request`.
    #[must_use]
    pub fn send(request: Request) -> Self {
        Self {
            decision: "send".to_owned(),
            request: Some(request),
            reason: None,
        }
    }

    /// The call may not leave, for `reason`, one of `CALL_REFUSALS`.
    #[must_use]
    pub fn refused(reason: &str) -> Self {
        Self {
            decision: "refused".to_owned(),
            request: None,
            reason: Some(reason.to_owned()),
        }
    }
}
