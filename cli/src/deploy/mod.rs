//! Deploying: building the project with pnpm and Vite, uploading the bundle with a deploy
//! credential, and answering what runs and what waits for a project admin. Its public interface is
//! what this file re-exports.

mod adapters;
mod application;
mod domain;
mod ports;

pub use adapters::pause::Sleep;
pub use adapters::platform::PlatformApi;
pub use adapters::pnpm::Pnpm;
pub use application::{Ports, Target, deploy};
pub use domain::{answer, runs};
