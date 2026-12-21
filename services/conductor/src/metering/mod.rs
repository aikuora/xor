//! Metering: what each answered model call consumed, by meter and kind, kept once per outcome
//! entry as its provider reported it, and priced when read. Its public interface is what this file
//! re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::postgres::PgMetering;
pub use application::{meter_model_tokens, model_tokens_of};
