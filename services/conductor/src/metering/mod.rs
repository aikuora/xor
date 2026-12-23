//! Metering: what each answered model call, each execution and each run attempt's compute
//! consumed, by meter and kind, kept once per record entry with the person who asked, and a
//! project's totals over a period. Its public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;
#[cfg(test)]
mod tests;

pub use adapters::http::router as operation_router;
pub use adapters::postgres::{PgMetering, usage_of};
pub use application::{meter_compute, meter_execution, meter_model_tokens, model_tokens_of};
pub use domain::Execution;
