//! Between the shared wire types and the module's own.

use super::super::domain::{Answer, Call, Request};

pub fn request_to_wire(request: &Request) -> wire::Request {
    wire::Request {
        project_id: request.project_id.clone(),
        run_id: request.run_id.clone(),
        connector: request.connector.clone(),
        method: request.method.clone(),
        path: request.path.clone(),
    }
}

pub fn call_to_wire(call: &Call) -> wire::Call {
    wire::Call {
        request: request_to_wire(&call.request),
        body: call.body.clone(),
    }
}

pub fn call_from_wire(call: wire::Call) -> Call {
    let request = call.request;
    Call {
        request: Request {
            project_id: request.project_id,
            run_id: request.run_id,
            connector: request.connector,
            method: request.method,
            path: request.path,
        },
        body: call.body,
    }
}

pub fn answer_to_wire(answer: Answer) -> wire::Answer {
    wire::Answer {
        status: answer.status,
        body: answer.body,
    }
}
