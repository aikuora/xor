//! The session: the operator credential kept for each platform in the system's keychain, and the
//! platform later commands use, kept in `xor`'s configuration folder. Its public interface is what
//! this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::config::ConfigFolder;
pub use adapters::keyring::SystemKeychain;
pub use adapters::prompt::TerminalPrompt;
pub use application::{Session, login, logout, session};
pub use domain::{Address, Credential};
