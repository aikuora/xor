//! Between the shared wire types and the module's own.

use super::super::domain::{Answer, Call};

/// The call as the record reads it: its signed request as it came, and its body.
pub fn call_to_wire(call: &Call) -> protocol::Call {
    protocol::Call {
        request: call.request.signed.clone(),
        body: call.body.clone(),
    }
}

pub fn answer_to_wire(answer: Answer) -> protocol::Answer {
    protocol::Answer {
        status: answer.status,
        body: answer.body,
    }
}
