//! The decider: it governs tool calls, hands out runs to `sandbox`, and records every call before
//! `egress` sends it. `conductor migrate` runs the database migrations; `conductor serve` serves
//! its APIs.

mod api;
mod config;
mod database;
mod governance;
mod http;
mod ids;
mod platform;
mod record;
mod runs;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use tokio::net::TcpListener;

use crate::config::{ServeConfig, migration_database_url};
use database::StoreError;
use platform::Platform;

#[derive(Debug, thiserror::Error)]
enum ServeError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("cannot listen: {0}")]
    Listen(#[from] std::io::Error),
    #[error("the migrations failed: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
}

/// Runs the embedded migrations as the role that owns the tables.
async fn migrate(url: &str) -> Result<(), ServeError> {
    let pool = database::connect(url).await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    Ok(())
}

/// The platform API, for apps and people.
fn platform_api(platform: Platform) -> Router {
    let (routes, _) = api::platform().split_for_parts();
    routes
        .layer(DefaultBodyLimit::max(http::BODY_LIMIT_BYTES))
        .with_state(platform)
}

/// The internal APIs, for `sandbox` and `egress`.
fn internal_api(platform: Platform) -> Router {
    let (routes, _) = api::work().merge(api::record()).split_for_parts();
    routes
        .layer(DefaultBodyLimit::max(http::BODY_LIMIT_BYTES))
        .with_state(platform)
}

/// Serves both APIs; the container's init process stops it.
async fn serve(config: ServeConfig) -> Result<(), ServeError> {
    let pool = database::connect(&config.database_url).await?;
    let platform = Platform::new(&pool);
    let public = TcpListener::bind(config.platform_address).await?;
    let internal = TcpListener::bind(config.internal_address).await?;
    let public = axum::serve(public, platform_api(platform.clone()));
    let internal = axum::serve(internal, internal_api(platform));
    tokio::try_join!(public.into_future(), internal.into_future())?;
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let command = std::env::args().nth(1).unwrap_or_default();
    match command.as_str() {
        "migrate" => migrate(&migration_database_url(&::config::environment())?).await?,
        "serve" => serve(ServeConfig::read(&::config::environment())?).await?,
        other => anyhow::bail!("unknown command `{other}`: use `migrate` or `serve`"),
    }
    Ok(())
}
