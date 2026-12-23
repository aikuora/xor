//! The credential store: it keeps credentials sealed for each project's key, stores only sealed
//! bytes `conductor` hands it once they open for their entry, and opens one credential for
//! `egress`. `vault migrate` runs the database migrations; `vault serve`, the default, serves the
//! credential API.

mod api;
mod callers;
mod config;
mod credentials;
mod database;
mod http;
mod ids;
mod keys;
mod vault;

use axum::Router;
use link::{Authority, Identity, Link, TlsListener};
use tokio::net::TcpListener;

use crate::config::{ServeConfig, migration_database_url};
use database::StoreError;
use vault::{Start, StartError, Vault};

/// Why `vault migrate` or `vault serve` stopped.
#[derive(Debug, thiserror::Error)]
enum VaultError {
    #[error("the migrations failed: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Start(#[from] StartError),
    #[error("cannot listen: {0}")]
    Io(#[from] std::io::Error),
    #[error("cannot serve TLS: {0}")]
    Tls(#[from] link::ServeError),
    #[error("OpenBao cannot be reached at its URL: {0}")]
    KeyService(#[from] link::ClientError),
}

/// Runs the migrations built into the binary, connected as the role that owns vault's tables.
async fn migrate(url: &str) -> Result<(), VaultError> {
    let owner = database::connect(url).await?;
    sqlx::migrate!("./migrations").run(&owner).await?;
    Ok(())
}

/// The credential API, for `conductor` and `egress`.
fn credential_api(vault: Vault) -> Router {
    let (routes, _) = api::credential().split_for_parts();
    routes.with_state(vault)
}

/// Serves the credential API over TLS; the container's init process stops it.
async fn serve(config: ServeConfig) -> Result<(), VaultError> {
    let identity = Identity::read(&config.tls.certificate, &config.tls.key)?;
    let pool = database::connect(&config.database_url).await?;
    let authority = Authority::read(&config.authority)?;
    let start = Start {
        openbao: Link::internal(&config.openbao_url, &authority)?,
        openbao_token: &config.openbao_token,
        conductor_key: &config.conductor_key,
        egress_key: &config.egress_key,
        requests: &config.requests,
    };
    let vault = Vault::start(&pool, &start).await?;
    let listener = TlsListener::new(TcpListener::bind(config.address).await?, &identity);
    axum::serve(listener, credential_api(vault)).await?;
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    match std::env::args().nth(1).as_deref() {
        Some("migrate") => migrate(&migration_database_url(&::config::environment())?).await?,
        None | Some("serve") => serve(ServeConfig::read(&::config::environment())?).await?,
        Some(other) => anyhow::bail!("unknown command `{other}`: use `migrate` or `serve`"),
    }
    Ok(())
}
