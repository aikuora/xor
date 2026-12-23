//! The action record: every approval's opening, answer or expiry, every external call and model
//! call before it leaves, each one's outcome once, an external call's as its step's answer, each
//! run's first start and how each of its attempts ended, what each project admin did, each refusal
//! a revocation caused, and each refusal of a known person, up to a cap per person, with the usage
//! each entry meters; and the state changes of projects, their deploy credentials and versions. Each
//! project's entries are numbered in the order they commit, with no gap. Its public interface is
//! what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::http::internal_router;
pub use adapters::logged::logged;
pub use adapters::postgres::PgRecord;
#[cfg(test)]
pub use adapters::turns as testing;
pub use application::{
    Answered, Change, Refused, call_facts, lose_model_call, model_call_limit, model_calls_settled,
    record_act, record_answer, record_attempt, record_call_refused, record_caller_refused,
    record_change, record_event_in, record_failed_runs, record_refusal, record_refused,
    record_refused_sign_in, record_started, refused_sign_ins, session_model_steps, settled,
    step_answer,
};
#[cfg(test)]
pub use domain::{Declared, Named};
pub use domain::{EntryKind, KeptOutcome, KeptStep, Logged, ModelCallTime, SessionStep};
pub use ports::{Pending, Turns};

#[cfg(test)]
mod tests;
