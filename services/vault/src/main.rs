//! The credential store: it gives `egress` the one credential a request's connector needs.
//! `vault` reads the credentials from its configuration, in plain text, until sealed credentials
//! and the key service exist.

mod config;
mod credentials;

use tokio::net::TcpListener;

use crate::config::Config;
use credentials::ConfiguredCredentials;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::read(&::config::environment())?;
    let source = ConfiguredCredentials::new(config.credentials);
    let listener = TcpListener::bind(config.address).await?;
    axum::serve(listener, credentials::router(source)).await?;
    Ok(())
}
