//! The call that leaves in place of the one a run's tool made: built only from the call as
//! `conductor` recorded it, its method, its path and its facts in canonical form, once the tool's
//! body holds exactly those facts, read with the same rules `conductor` read it by. Nothing else of
//! the tool's body or of its request leaves: a field no fact declares, a header's name among them,
//! a key given twice, a number not in its shortest form, or another fact or value sends nothing.

use protocol::{FactsError, canonical};

use super::{Call, Request};

/// Why a call's body is not the facts `conductor` recorded for it, so nothing of it leaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotItsFacts {
    /// The body is not a JSON object of facts, each written one way.
    #[error(transparent)]
    Unread(#[from] FactsError),
    /// The body holds other facts, or other values, than the recorded call's.
    #[error("the call's body holds other facts than the recorded call's")]
    Other,
}

/// A run's call as `conductor` recorded it: its entry, and the method, the path and the facts in
/// canonical form it leaves with, the empty text for a call without facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recorded {
    pub entry: i64,
    pub method: String,
    pub path: String,
    pub facts: String,
}

/// The call as it leaves: the request it travels under, for its connector and its step, and the
/// method, path and body the record answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leaving {
    pub request: Request,
    pub method: String,
    pub path: String,
    pub body: String,
}

impl Call {
    /// The tool's body read as facts in canonical form, by the rules `conductor` reads it with; an
    /// empty body has none, and is the empty text.
    pub fn facts(&self) -> Result<String, NotItsFacts> {
        Ok(canonical(&self.body, None)?)
    }

    /// The call as it leaves, built only from `recorded`, once the tool's body, read as `facts`,
    /// holds exactly the recorded facts.
    pub fn leaving(&self, facts: &str, recorded: Recorded) -> Result<Leaving, NotItsFacts> {
        if facts != recorded.facts {
            return Err(NotItsFacts::Other);
        }
        Ok(Leaving {
            request: self.request.clone(),
            method: recorded.method,
            path: recorded.path,
            body: recorded.facts,
        })
    }
}

#[cfg(test)]
mod tests {
    use protocol::CallClaims;

    use super::super::Request;
    use super::*;

    /// The facts every call here was recorded with, approved as they would be for a write.
    const APPROVED: &str = r#"{"count":180,"text":"hello"}"#;

    /// The call of a tool whose body is `body`, under a request for the notes connector's `create`.
    fn call(body: &str) -> Call {
        Call {
            request: Request {
                signed: "signed".to_owned(),
                project_id: "0b0e7f4e-7c55-4c4e-9d55-6b1d2f0c9a01".to_owned(),
                call: CallClaims {
                    run_id: "5f3c2a10-9b1e-4d3a-8f61-2c7e9d4b8a22".to_owned(),
                    step_id: "3a7c9e21-4b5d-4f6e-8a1b-2c3d4e5f6a7b".to_owned(),
                    sequence: 1,
                    connector: "notes".to_owned(),
                    endpoint: "create".to_owned(),
                    method: "POST".to_owned(),
                    path: "/notes".to_owned(),
                },
            },
            body: body.to_owned(),
        }
    }

    /// The call as `conductor` recorded it, with `facts`.
    fn recorded(facts: &str) -> Recorded {
        Recorded {
            entry: 7,
            method: "POST".to_owned(),
            path: "/notes".to_owned(),
            facts: facts.to_owned(),
        }
    }

    /// The call `body` leaves as, recorded with `facts`.
    fn left(body: &str, facts: &str) -> Result<Leaving, NotItsFacts> {
        let call = call(body);
        call.leaving(&call.facts()?, recorded(facts))
    }

    #[test]
    fn the_body_that_leaves_is_the_recorded_facts_however_the_tool_spaced_or_ordered_them() {
        for body in [
            APPROVED,
            r#"{ "text": "hello", "count": 180 }"#,
            "{\n  \"count\": 180,\n  \"text\": \"hel\\u006co\"\n}",
        ] {
            let leaving = left(body, APPROVED).map(|left| left.body);
            assert_eq!(leaving, Ok(APPROVED.to_owned()), "{body}");
        }
        assert_eq!(left("", "").map(|left| left.body), Ok(String::new()));
    }

    /// External calls attack 1: a fact other than the recorded one, or the recorded one written
    /// another way, sends nothing.
    #[test]
    fn a_fact_other_than_the_approved_one_or_written_another_way_sends_nothing() {
        for (body, refused) in [
            (r#"{"count":181,"text":"hello"}"#, NotItsFacts::Other),
            (r#"{"count":180,"text":"Hello"}"#, NotItsFacts::Other),
            (r#"{"count":"180","text":"hello"}"#, NotItsFacts::Other),
            (r#"{"count":18000,"text":"hello"}"#, NotItsFacts::Other),
            (r#"{"text":"hello"}"#, NotItsFacts::Other),
            ("", NotItsFacts::Other),
            (
                r#"{"count":1.8e2,"text":"hello"}"#,
                NotItsFacts::Unread(FactsError::NotShortest),
            ),
            (
                r#"{"count":180.0,"text":"hello"}"#,
                NotItsFacts::Unread(FactsError::NotShortest),
            ),
            (
                r#"{"count":180,"text":"hello","text":"other"}"#,
                NotItsFacts::Unread(FactsError::Duplicate),
            ),
            (
                r#"{"count":180,"text":"other","text":"hello"}"#,
                NotItsFacts::Unread(FactsError::Duplicate),
            ),
        ] {
            assert_eq!(left(body, APPROVED), Err(refused), "{body}");
        }
    }

    /// External calls attack 2: the recorded fact in one place and another value elsewhere, under
    /// a name in another case, with `.` for `_`, behind brackets or nested, sends nothing; so do
    /// recorded facts not in canonical form, or naming more than the body holds.
    #[test]
    fn the_approved_fact_beside_another_value_elsewhere_sends_nothing() {
        for body in [
            r#"{"count":180,"text":"hello","Text":"other"}"#,
            r#"{"count":180,"text":"hello","TEXT":"other"}"#,
            r#"{"count":180,"text":"hello","te.xt":"other"}"#,
            r#"{"count":180,"text":"hello","text[]":"other"}"#,
            r#"{"count":180,"text":"hello","text[0]":"other"}"#,
            r#"{"count":180,"text":"hello","note":{"text":"other"}}"#,
        ] {
            assert_eq!(left(body, APPROVED), Err(NotItsFacts::Other), "{body}");
        }
        let spaced = r#"{"count": 180, "text": "hello"}"#;
        assert_eq!(left(APPROVED, spaced), Err(NotItsFacts::Other));
        let more = r#"{"count":180,"tags":["a"],"text":"hello"}"#;
        assert_eq!(left(APPROVED, more), Err(NotItsFacts::Other));
    }

    /// External calls attack 5: a tool's call has no headers of its own, so a header it tries to
    /// set is a field of its body the recorded facts do not hold, and sends nothing.
    #[test]
    fn a_header_the_tool_tries_to_set_is_a_field_no_fact_declares_and_sends_nothing() {
        for header in [
            "Authorization",
            "authorization",
            "Host",
            "Content-Length",
            "Idempotency-Key",
            "X-HTTP-Method-Override",
            "Range",
        ] {
            let body = format!(r#"{{"count":180,"text":"hello","{header}":"forged"}}"#);
            assert_eq!(left(&body, APPROVED), Err(NotItsFacts::Other), "{header}");
        }
    }

    /// What leaves is the call as recorded: its method and path the record's, not the request's.
    #[test]
    fn the_method_and_path_that_leave_are_the_recorded_ones() {
        let call = call(APPROVED);
        let mut answered = recorded(APPROVED);
        answered.method = "PUT".to_owned();
        answered.path = "/notes/1".to_owned();
        let leaving = call.leaving(&call.facts().unwrap(), answered).unwrap();
        assert_eq!(
            (leaving.method.as_str(), leaving.path.as_str()),
            ("PUT", "/notes/1")
        );
        assert_eq!(leaving.request, call.request);
    }
}
