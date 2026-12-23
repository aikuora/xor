//! The call that leaves in place of the one a run's tool made: its request, with a body built only
//! from the facts its request names, once the tool's body holds exactly those, read in canonical
//! form with its endpoint's declaration, with the same rules `conductor` read it by. Nothing else
//! of the tool's body leaves: a field no fact declares, a header's name among them, a key given
//! twice, a number not in its shortest form, or another fact or value sends nothing.

use protocol::{FactsError, canonical};

use super::Call;

/// Why a call's body is not its request's facts, so nothing of it leaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NotItsFacts {
    /// The body is not a JSON object of the facts its endpoint declares, each written one way.
    #[error(transparent)]
    Unread(#[from] FactsError),
    /// The body holds other facts, or other values, than its request's.
    #[error("the call's body holds other facts than its request's")]
    Other,
}

impl Call {
    /// The call as it leaves: its request, with its request's facts as its body, once its body
    /// holds exactly those facts in canonical form; an empty body for a call without facts.
    pub fn leaving(&self) -> Result<Self, NotItsFacts> {
        let named = &self.request.call;
        let declared = named.declaration.as_ref();
        let read = canonical(&self.body, declared.map(|declared| &declared.body))?;
        if read != named.facts {
            return Err(NotItsFacts::Other);
        }
        Ok(Self {
            request: self.request.clone(),
            body: named.facts.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use protocol::{CallClaims, Declaration};

    use super::super::Request;
    use super::*;

    /// The facts of every call here, approved as they would be for a write.
    const APPROVED: &str = r#"{"count":180,"text":"hello"}"#;

    /// The call of a tool whose body is `body`, its request naming `APPROVED` as its facts with the
    /// endpoint's declaration of `count` and `text` in the body.
    fn call(body: &str) -> Call {
        let declaration = Declaration {
            body: ["count", "text"].map(str::to_owned).into(),
        };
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
                    declaration: Some(declaration),
                    facts: APPROVED.to_owned(),
                },
            },
            body: body.to_owned(),
        }
    }

    #[test]
    fn the_body_that_leaves_is_its_requests_facts_however_the_tool_spaced_or_ordered_them() {
        for body in [
            APPROVED,
            r#"{ "text": "hello", "count": 180 }"#,
            "{\n  \"count\": 180,\n  \"text\": \"hel\\u006co\"\n}",
        ] {
            assert_eq!(
                call(body).leaving().map(|left| left.body),
                Ok(APPROVED.to_owned()),
                "{body}"
            );
        }
        let mut empty = call("");
        empty.request.call.facts = String::new();
        assert_eq!(empty.leaving().map(|left| left.body), Ok(String::new()));
    }

    /// External calls attack 1: a fact other than the approved one, or the approved one written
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
            (
                r#"{"count":180,"text":"hello","text":"other"}"#,
                NotItsFacts::Unread(FactsError::Duplicate),
            ),
        ] {
            assert_eq!(call(body).leaving(), Err(refused), "{body}");
        }
    }

    /// External calls attack 2: the approved fact in one place and another value elsewhere, under
    /// a name in another case, with `.` for `_`, behind brackets or nested, sends nothing; so does
    /// a request whose facts are not in canonical form, or name more than the body holds.
    #[test]
    fn the_approved_fact_beside_another_value_elsewhere_sends_nothing() {
        let undeclared = NotItsFacts::Unread(FactsError::Undeclared);
        for body in [
            r#"{"count":180,"text":"hello","Text":"other"}"#,
            r#"{"count":180,"text":"hello","TEXT":"other"}"#,
            r#"{"count":180,"text":"hello","te.xt":"other"}"#,
            r#"{"count":180,"text":"hello","text[]":"other"}"#,
            r#"{"count":180,"text":"hello","text[0]":"other"}"#,
            r#"{"count":180,"text":"hello","note":{"text":"other"}}"#,
        ] {
            assert_eq!(call(body).leaving(), Err(undeclared), "{body}");
        }
        let mut spaced = call(APPROVED);
        spaced.request.call.facts = r#"{"count": 180, "text": "hello"}"#.to_owned();
        assert_eq!(spaced.leaving(), Err(NotItsFacts::Other));
        let mut more = call(APPROVED);
        more.request.call.facts = r#"{"count":180,"tags":["a"],"text":"hello"}"#.to_owned();
        assert_eq!(more.leaving(), Err(NotItsFacts::Other));
        let mut undeclaring = call(r#"{"Text":"other","count":180,"text":"hello"}"#);
        undeclaring.request.call.declaration = None;
        assert_eq!(undeclaring.leaving(), Err(NotItsFacts::Other));
    }

    /// External calls attack 5: a tool's call has no headers of its own, so a header it tries to
    /// set is a field of its body that no fact declares, and sends nothing.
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
            assert_eq!(
                call(&body).leaving(),
                Err(NotItsFacts::Unread(FactsError::Undeclared)),
                "{header}"
            );
        }
    }
}
