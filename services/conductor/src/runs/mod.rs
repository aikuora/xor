//! Runs of tool calls: what was asked, handing each out once, every call it asks for as a step of
//! the run, its attempts, waiting and replayed, and how each ended, a run whose step was rejected
//! or whose approval expired among them. Its public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;
#[cfg(test)]
mod tests;

pub use adapters::http::{internal_router, platform_router};
pub use adapters::postgres::{PgRuns, names_of};
pub use application::{
    allow_step, call_of, end_step, fail, hold_person, mark_step, person_in, person_of,
    request_session_tool_call, running_tool, session_run, session_runs, step_of,
};
pub use domain::{
    CallFacts, Refusal, RunCall, RunState, Sent, Step, StepState, canonical, holds_nul, judge,
};
pub use ports::{Pending, Sessions};
