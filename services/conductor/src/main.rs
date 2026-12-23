//! The decider: it governs tool calls, hands out runs to `sandbox`, and records every call before
//! `egress` sends it. `conductor migrate` runs the database migrations; `conductor install` makes
//! the operator's credential at first start and prints it; `conductor serve` serves its APIs, takes
//! up agents' turns and writes the event feed.

mod agents;
mod api;
mod callers;
mod config;
mod console;
mod credentials;
mod database;
mod deploys;
mod events;
mod governance;
mod http;
mod identity;
mod ids;
mod metering;
mod platform;
mod record;
mod requests;
mod runs;
mod streams;
mod tenancy;
mod trees;
mod vault;

use std::io::Write;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::middleware;
use link::{Authority, Identity, Link, TlsListener};
use tokio::net::TcpListener;

use crate::config::{ServeConfig, application_database_url, migration_database_url};
use database::StoreError;
use platform::Platform;

#[derive(Debug, thiserror::Error)]
enum ServeError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("cannot listen or write: {0}")]
    Io(#[from] std::io::Error),
    #[error("the migrations failed: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    #[error("vault or egress cannot be reached at its URL: {0}")]
    Unit(#[from] link::ClientError),
    #[error("the internal listener cannot serve TLS: {0}")]
    Tls(#[from] link::ServeError),
    #[error(transparent)]
    Console(#[from] console::ConsoleError),
}

/// Runs the embedded migrations as the role that owns the tables.
async fn migrate(url: &str) -> Result<(), ServeError> {
    let pool = database::connect(url).await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    Ok(())
}

/// Makes the operator's credential at first start and writes it to standard output, the only time
/// it is shown; later starts say it exists. This command's output is its whole purpose, so it
/// writes to the stream it was given instead of printing from anywhere in conductor.
async fn install(url: &str) -> Result<(), ServeError> {
    let pool = database::connect(url).await?;
    let text = match tenancy::install(&tenancy::PgTenancy::new(pool)).await? {
        Some(secret) => format!(
            "operator credential: {secret}\nIt is shown only now. Sign in with `xor login --operator <address>`.\n"
        ),
        None => {
            "The operator credential was made at first start and is not shown again.\n".to_owned()
        }
    };
    std::io::stdout().lock().write_all(text.as_bytes())?;
    Ok(())
}

/// The public listener's APIs: the platform API, for apps and people, the governance API, for a
/// project's admins, and the operation, events and deploy APIs.
fn platform_api(platform: Platform) -> Router {
    let (governance, _) = api::governance().split_for_parts();
    // Only the governance routes answer across origins, and only the registered clients' origins.
    let governance = governance.layer(middleware::from_fn_with_state(
        platform.governing.clients.clone(),
        http::cross_origin,
    ));
    let (routes, _) = api::platform()
        .merge(api::operation())
        .merge(api::events())
        .merge(api::deploy())
        .split_for_parts();
    routes
        .merge(governance)
        .layer(DefaultBodyLimit::max(http::BODY_LIMIT_BYTES))
        .with_state(platform)
}

/// The platform API with `console`'s files, when the operator configured their folder.
fn public_api(platform: Platform, files: Option<console::Files>) -> Router {
    let api = platform_api(platform);
    match files {
        Some(files) => api.merge(console::router(files)),
        None => api,
    }
}

/// The internal APIs, for `sandbox` and `egress`, each route only for its own caller.
fn internal_api(platform: Platform) -> Router {
    let (routes, _) = api::work().merge(api::record()).split_for_parts();
    routes
        .route_layer(middleware::from_fn_with_state(
            platform.clone(),
            callers::admit,
        ))
        .layer(DefaultBodyLimit::max(http::BODY_LIMIT_BYTES))
        .with_state(platform)
}

/// `vault` and `egress`, each reached through one client trusting only the installation's
/// authority, whose connections and TLS sessions its callers share.
fn units(
    config: &ServeConfig,
    requests: &requests::Requests,
) -> Result<platform::Units, ServeError> {
    let authority = Authority::read(&config.tls.authority)?;
    let egress = Link::internal(&config.egress_url, &authority)?.with_key(&config.outbound_key);
    Ok(platform::Units {
        vault: vault::VaultApi::new(
            Link::internal(&config.vault_url, &authority)?,
            &config.vault_key,
        ),
        egress: identity::EgressApi::new(egress.clone(), requests.clone(), config.engine.clone()),
        models: agents::EgressModels::new(egress, config.model_calls, requests.clone()),
    })
}

/// Serves both APIs, the internal ones over TLS; the container's init process stops it.
async fn serve(config: ServeConfig) -> Result<(), ServeError> {
    let requests = requests::Requests::new(config.requests.clone());
    let units = units(&config, &requests)?;
    let internal = &config.tls.internal;
    let identity = Identity::read(&internal.certificate, &internal.key)?;
    let files = config
        .console_dir
        .as_deref()
        .map(console::Files::read)
        .transpose()?;
    let pool = database::connect(&config.database_url).await?;
    let configured = platform::Configured {
        console: config.console,
        issuers: config.issuers,
        team: config.team,
        engine: config.engine,
        signing: config.signing,
        governing: config.governing,
        requests,
        approvals: config.approvals,
        callers: config.callers,
    };
    let platform = Platform::new(&pool, units, configured);
    let public = TcpListener::bind(config.platform_address).await?;
    let internal = TlsListener::new(TcpListener::bind(config.internal_address).await?, &identity);
    let public = axum::serve(public, public_api(platform.clone(), files));
    let origin = platform.console.address.origin().to_owned();
    let feed = tokio::spawn(events::serve_feed(pool.clone(), origin, config.retention));
    let turns = tokio::spawn(agents::serve_turns(platform.clone(), pool));
    let expiry = tokio::spawn(governance::serve_expiry(platform.clone()));
    let internal = axum::serve(internal, internal_api(platform));
    let served = tokio::try_join!(public.into_future(), internal.into_future());
    feed.abort();
    turns.abort();
    expiry.abort();
    served?;
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let command = std::env::args().nth(1).unwrap_or_default();
    match command.as_str() {
        "migrate" => migrate(&migration_database_url(&::config::environment())?).await?,
        "install" => install(&application_database_url(&::config::environment())?).await?,
        "serve" => serve(ServeConfig::read(&::config::environment())?).await?,
        other => anyhow::bail!("unknown command `{other}`: use `migrate`, `install` or `serve`"),
    }
    Ok(())
}
