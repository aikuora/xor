//! The only way out of the platform: it sends a run's call to its external system, with the
//! connector's credential, only after `conductor` recorded the call, and strikes the credential
//! from what it answers.

mod api;
mod calls;
mod config;

use std::sync::Arc;

use axum::Router;
use tokio::net::TcpListener;

use crate::config::Config;
use calls::{ConductorRecorder, Connectors, EgressPorts, VaultCredentials};

/// The call API, sending through `ports`.
fn call_api(ports: EgressPorts) -> Router {
    let (routes, _) = api::calls().split_for_parts();
    routes.with_state(Arc::new(ports))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::read(&::config::environment())?;
    let ports = calls::Ports {
        recorder: ConductorRecorder::new(&config.conductor_url)?,
        credentials: VaultCredentials::new(&config.vault_url, &config.vault_key)?,
        external: Connectors::new(&config.connectors)?,
    };
    let listener = TcpListener::bind(config.address).await?;
    axum::serve(listener, call_api(ports)).await?;
    Ok(())
}
