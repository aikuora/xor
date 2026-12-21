//! The action record: every approval, every external call and model call before it leaves, each
//! model call's outcome once, how each run ended, what each project admin did, and each refusal a
//! revocation caused. Its public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::http::internal_router;
pub use adapters::postgres::PgRecord;
pub use adapters::turns::NoSessions;
#[cfg(test)]
pub use adapters::turns::testing;
pub use application::{
    call_facts, model_calls_settled, record_act, record_event, record_failed_runs, record_refusal,
    record_refused_sign_in, refused_sign_ins, settled,
};
pub use domain::EntryKind;
pub use ports::Turns;

#[cfg(test)]
mod tests;
