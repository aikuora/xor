//! Callers: which unit asks vault, known by its service key, so each route answers only its own
//! caller. How a caller proves who it is stays behind this interface: today a key compared by its
//! hash, later a signed request. Its public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::postgres::PgHasher;
pub use application::{KnownError, Refusal, admit, known};
pub use domain::{Caller, Callers};
