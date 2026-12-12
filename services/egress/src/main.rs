//! The only way out of the platform: it sends a run's call to its external system, with the
//! connector's credential, only after `conductor` recorded the call, and strikes the credential
//! from what it answers.

mod calls;
mod config;

use tokio::net::TcpListener;

use crate::config::Config;
use calls::{ConductorRecorder, Connectors, VaultCredentials};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::read(&::config::environment())?;
    let ports = calls::Ports {
        recorder: ConductorRecorder::new(&config.conductor_url)?,
        credentials: VaultCredentials::new(&config.vault_url)?,
        external: Connectors::new(&config.connectors)?,
    };
    let listener = TcpListener::bind(config.address).await?;
    axum::serve(listener, calls::router(ports)).await?;
    Ok(())
}
