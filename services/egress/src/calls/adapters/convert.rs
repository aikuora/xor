//! Between the shared wire types and the module's own.

use super::super::domain::{Answer, Call};

pub fn call_to_wire(call: &Call) -> protocol::Call {
    protocol::Call {
        request: call.request.clone(),
        body: call.body.clone(),
    }
}

pub fn call_from_wire(call: protocol::Call) -> Call {
    Call {
        request: call.request,
        body: call.body,
    }
}

pub fn answer_to_wire(answer: Answer) -> protocol::Answer {
    protocol::Answer {
        status: answer.status,
        body: answer.body,
    }
}
