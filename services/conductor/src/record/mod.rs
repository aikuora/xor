//! The action record: every approval, every external call before it leaves, and how each run
//! ended. Its public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::http::internal_router;
pub use adapters::postgres::PgRecord;
pub use application::{record_event, record_refused_sign_in, refused_sign_ins};
pub use domain::EntryKind;

#[cfg(test)]
mod tests;
