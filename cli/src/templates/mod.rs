//! Templates: starting a project's `xor/` from one of the examples on `main` of `aikuora/xor`. Its
//! public interface is what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::archive::{BASE, DOWNLOAD_MAX_BYTES, GitHubArchive};
pub use adapters::choose::TerminalChoose;
pub use adapters::folder::LocalFolder;
pub use application::{Outcome, Pick, Ports, init};
pub use domain::{TemplateName, created, list};
