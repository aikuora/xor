//! Signed requests for egress's tests, under one key made for the test process, as `conductor`
//! would sign them, and their claims read back as a fake `conductor` or `vault` reads them.

use std::sync::OnceLock;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use protocol::{RequestCheckers, RequestClaims, RequestKeys};
use serde_json::{Value, json};

/// The key every test's requests are signed with.
pub fn keys() -> &'static RequestKeys {
    static KEYS: OnceLock<RequestKeys> = OnceLock::new();
    KEYS.get_or_init(|| RequestKeys::read(&protocol::testing::key_line().unwrap()).unwrap())
}

/// The public half of `keys`, as egress reads it from its file.
pub fn checkers() -> RequestCheckers {
    keys().checkers().clone()
}

/// The request for `named`, the project and what its purpose names beside `purpose`, issued now.
pub fn signed(purpose: &str, named: &Value) -> String {
    let now = protocol::unix_now();
    let mut claims = json!({
        "jti": "8c2e5f4a-1b3d-4e6f-9a0b-2c3d4e5f6a7b",
        "iat": now,
        "exp": now + protocol::REQUEST_LIFETIME_SECONDS,
        "purpose": purpose,
    });
    claims
        .as_object_mut()
        .unwrap()
        .extend(named.as_object().unwrap().clone());
    let claims: RequestClaims = serde_json::from_value(claims).unwrap();
    keys().sign(&claims).unwrap()
}

/// A run's call, `{request, body}`, with its request, written as its claims, signed.
pub fn signed_call(call: &Value) -> Value {
    json!({"request": signed("connector", &call["request"]), "body": call["body"]})
}

/// The request for the model call `asked` is, naming its project, session, session step,
/// provider and model.
pub fn model_request(asked: &Value) -> String {
    let named = [
        "project_id",
        "session_id",
        "session_step",
        "provider",
        "model",
    ]
    .map(|name| (name.to_owned(), asked[name].clone()));
    signed("model", &Value::Object(named.into_iter().collect()))
}

/// The request for a code exchange of `project_id` with `issuer`.
pub fn oidc_request(project_id: &str, issuer: &str) -> String {
    signed(
        "oidc-client",
        &json!({"project_id": project_id, "issuer": issuer}),
    )
}

/// The claims `request` carries, read without checking it, as a fake reads them.
pub fn claims(request: &Value) -> Value {
    let part = request.as_str().unwrap().split('.').nth(1).unwrap();
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(part).unwrap()).unwrap()
}
