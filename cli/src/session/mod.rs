//! The session: which platform later commands use, and the operator credential kept for each
//! platform in the system's keychain. Its public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::keyring::SystemKeychain;
pub use adapters::prompt::TerminalPrompt;
pub use application::{Session, login, session};
pub use domain::{Address, Credential};
