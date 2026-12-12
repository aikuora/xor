//! The credential store: it gives `egress` the one credential a request's connector needs.
//! `vault` reads the credentials from its configuration, in plain text, until sealed credentials
//! and the key service exist.

mod api;
mod config;
mod credentials;

use axum::Router;
use tokio::net::TcpListener;

use crate::config::Config;
use credentials::ConfiguredCredentials;

/// The credential API, answering from `source`.
fn credential_api(source: ConfiguredCredentials) -> Router {
    let (routes, _) = api::credential().split_for_parts();
    routes.with_state(source)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::read(&::config::environment())?;
    let source = ConfiguredCredentials::new(config.credentials);
    let listener = TcpListener::bind(config.address).await?;
    axum::serve(listener, credential_api(source)).await?;
    Ok(())
}
