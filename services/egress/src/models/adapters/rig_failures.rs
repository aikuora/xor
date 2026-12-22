//! What a failure of rig tells: an answer cut by `link`'s limits, a refusal by its reason as far as
//! the provider tells it, a limit of use with the wait the provider asked for, or a provider that
//! could not answer.

use std::error::Error;
use std::time::{Duration, SystemTime};

use link::ClientError;
use rig_core::ProviderError;
use serde_json::Value;

use super::super::domain::{FailureCode, ModelFailure, ProviderKind, failure};

/// What `error`, of a provider of `kind`, tells.
pub fn failed(error: &ProviderError, kind: ProviderKind) -> ModelFailure {
    if let Some(code) = cut(error) {
        return failure(code);
    }
    let refused = error.provider_response().and_then(|response| {
        let status = response.status?.as_u16();
        let body = serde_json::from_str(&response.body).unwrap_or(Value::Null);
        Some(refusal(kind, status, &body))
    });
    let code = refused.unwrap_or(FailureCode::ProviderUnavailable);
    let retry_after = (code == FailureCode::RateLimited)
        .then(|| error.report().retry_after(SystemTime::now()))
        .flatten()
        .map(seconds);
    ModelFailure { code, retry_after }
}

/// `wait` in whole seconds, rounded up, so a client never asks again too soon.
fn seconds(wait: Duration) -> u32 {
    let whole = wait
        .as_secs()
        .saturating_add(u64::from(wait.subsec_nanos() > 0));
    u32::try_from(whole).unwrap_or(u32::MAX)
}

/// The code of an answer `link` cut: over its size, past its deadline, or silent too long.
fn cut(error: &ProviderError) -> Option<FailureCode> {
    let ProviderError::Http(transport) = error else {
        return None;
    };
    let mut cause: Option<&(dyn Error + 'static)> = Some(&**transport);
    while let Some(found) = cause {
        match found.downcast_ref::<ClientError>() {
            Some(ClientError::TooLarge(_)) => return Some(FailureCode::AnswerTooLarge),
            Some(ClientError::TooSlow(_)) => return Some(FailureCode::AnswerTooSlow),
            Some(_) => return None,
            None => cause = found.source(),
        }
    }
    None
}

/// Why the provider of `kind` refused, told by the `status` it answered and the type or code of the
/// error in its `body`.
///
/// Decision: each reason only as each provider documents it. A 402 tells no balance left; `OpenAI`
/// tells it also by the code of a 429, and any other 429 is a limit of use. A reasoning refused is
/// told by the code and parameter of `OpenAI`'s error, and by the text of Anthropic's, which names
/// it nowhere else; an input longer than the model reads by `OpenAI`'s `context_length_exceeded`
/// and by Anthropic's text "prompt is too long". Any other request the provider will not take is
/// refused; a provider that failed, timed out or is overloaded is unavailable.
fn refusal(kind: ProviderKind, status: u16, body: &Value) -> FailureCode {
    let error = &body["error"];
    match status {
        402 => FailureCode::NoBalance,
        401 => FailureCode::KeyRefused,
        403 => FailureCode::NotPermitted,
        404 => FailureCode::ModelNotFound,
        429 => limited(kind, error),
        400 => bad_request(kind, error),
        408 => FailureCode::ProviderUnavailable,
        _ if (400..500).contains(&status) => FailureCode::ProviderRefused,
        _ => FailureCode::ProviderUnavailable,
    }
}

/// A 429: no balance left when `OpenAI` says so by its code or type, a limit of use otherwise.
fn limited(kind: ProviderKind, error: &Value) -> FailureCode {
    let code = error["code"].as_str().unwrap_or_default();
    if kind == ProviderKind::Openai && (unpaid(code) || error["type"] == "insufficient_quota") {
        FailureCode::NoBalance
    } else {
        FailureCode::RateLimited
    }
}

/// A 400: an input too long or a reasoning refused, each told as its provider tells it, or any
/// other request refused.
fn bad_request(kind: ProviderKind, error: &Value) -> FailureCode {
    let text = error["message"].as_str().unwrap_or_default();
    let code = error["code"].as_str().unwrap_or_default();
    let (too_long, reasoning) = match kind {
        ProviderKind::Anthropic => (
            text.starts_with("prompt is too long"),
            names_reasoning(text),
        ),
        ProviderKind::Openai => (
            code == "context_length_exceeded",
            refuses_reasoning(code, error),
        ),
    };
    if too_long {
        FailureCode::InputTooLong
    } else if reasoning {
        FailureCode::ReasoningRefused
    } else {
        FailureCode::ProviderRefused
    }
}

/// Whether `OpenAI`'s code says the account has no balance left.
fn unpaid(code: &str) -> bool {
    [
        "insufficient_quota",
        "credit_balance_exhausted",
        "billing_hard_limit_reached",
    ]
    .contains(&code)
}

/// Whether Anthropic's text is about reasoning: thinking, or the effort it is given.
fn names_reasoning(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    text.contains("thinking") || text.contains("effort")
}

/// Whether `OpenAI`'s error refuses a reasoning parameter or value.
fn refuses_reasoning(code: &str, error: &Value) -> bool {
    let param = error["param"].as_str().unwrap_or_default();
    matches!(code, "unsupported_parameter" | "unsupported_value") && param.starts_with("reasoning")
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;
    use FailureCode::{
        InputTooLong, KeyRefused, ModelNotFound, NoBalance, NotPermitted, ProviderRefused,
        ProviderUnavailable, RateLimited, ReasoningRefused,
    };

    /// Each status and body of `kind`'s answer is told as its failure.
    fn told(kind: ProviderKind, cases: &[(u16, &Value, FailureCode)]) {
        for &(status, body, code) in cases {
            assert_eq!(
                refusal(kind, status, body),
                code,
                "{kind:?} {status} {body}"
            );
        }
    }

    #[test]
    fn each_anthropic_refusal_is_told_by_its_own_shape() {
        let none = json!({});
        let long = json!({"type": "error", "error": {
            "type": "invalid_request_error", "message": "prompt is too long: 9 tokens > 8"}});
        let thinking = json!({"error": {
            "type": "invalid_request_error", "message": "Extended thinking is not supported"}});
        let unpaid = json!({"error": {"code": "insufficient_quota"}});
        told(
            ProviderKind::Anthropic,
            &[
                (401, &none, KeyRefused),
                (404, &none, ModelNotFound),
                (402, &none, NoBalance),
                (429, &unpaid, RateLimited),
                (400, &long, InputTooLong),
                (400, &thinking, ReasoningRefused),
                (529, &none, ProviderUnavailable),
            ],
        );
    }

    #[test]
    fn each_openai_refusal_is_told_by_its_own_shape() {
        let none = json!({});
        let long = json!({"error": {"code": "context_length_exceeded"}});
        let reasoning =
            json!({"error": {"code": "unsupported_parameter", "param": "reasoning.effort"}});
        let unpaid = json!({"error": {"code": "insufficient_quota"}});
        let limited = json!({"error": {"code": "rate_limit_exceeded"}});
        told(
            ProviderKind::Openai,
            &[
                (403, &none, NotPermitted),
                (429, &unpaid, NoBalance),
                (429, &limited, RateLimited),
                (400, &long, InputTooLong),
                (400, &reasoning, ReasoningRefused),
                (400, &none, ProviderRefused),
                (503, &none, ProviderUnavailable),
                (408, &none, ProviderUnavailable),
            ],
        );
    }

    #[test]
    fn a_wait_is_told_in_whole_seconds_rounded_up() {
        assert_eq!(seconds(Duration::from_secs(7)), 7);
        assert_eq!(seconds(Duration::from_millis(7_001)), 8);
        assert_eq!(seconds(Duration::from_secs(u64::MAX)), u32::MAX);
    }
}
