//! The action record: every approval, every external call before it leaves, how each run ended,
//! what each project admin did, and each refusal a revocation caused. Its public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::http::internal_router;
pub use adapters::postgres::PgRecord;
pub use application::{
    record_act, record_event, record_failed_runs, record_refused_sign_in, refused_sign_ins, settled,
};
pub use domain::EntryKind;

#[cfg(test)]
mod tests;
