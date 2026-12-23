//! The only way out of the platform: it sends a run's call to its external system, built only from
//! its request's facts, with the connector's credential, only after `conductor` recorded the call,
//! and strikes the credential from what it answers; it reaches the OIDC providers `conductor` signs
//! people in with, each only at the base URL the operator configured for it; and it sends a
//! session's model call to its provider, once `conductor` recorded it, with the key of that
//! provider, striking the key from the answer it streams back.

mod api;
mod calls;
mod config;
mod models;
mod oidc;
#[cfg(test)]
mod testing;

use std::sync::Arc;

use axum::{Router, middleware};
use link::{Authority, Identity, Link, TlsListener};
use tokio::net::TcpListener;

use crate::api::{Caller, Outbound};
use crate::config::Config;
use calls::{ConductorRecorder, Connectors, EgressPorts, VaultCredentials};
use models::{ANSWER_LIMITS, CallModel, ConductorRecords, ModelPorts, RigProviders, VaultKeys};
use oidc::{Oidc, OidcPorts, ProviderLinks, SystemClock, VaultSecrets};

/// The call API, sending through `ports`.
fn call_api(ports: EgressPorts) -> Router {
    let (routes, _) = api::calls().split_for_parts();
    routes.with_state(Arc::new(ports))
}

/// The outbound requests API, only for `caller`, reaching the OIDC providers through `oidc` and
/// the model providers through `models`.
fn outbound_api(oidc: OidcPorts, models: ModelPorts, caller: Caller) -> Router {
    let (routes, _) = api::outbound().split_for_parts();
    routes
        .route_layer(middleware::from_fn_with_state(Arc::new(caller), api::admit))
        .with_state(Outbound {
            oidc: Arc::new(oidc),
            models: Arc::new(models),
        })
}

/// `conductor` and `vault`, each reached through one client trusting only the installation's
/// authority, whose connections and TLS sessions every port shares.
struct Units {
    conductor: Link,
    vault: Link,
}

/// The model calls' ports, each reaching what `config` names, every answer within the production
/// limits and read for as long as the operator set.
fn model_ports(config: &Config, units: &Units) -> anyhow::Result<ModelPorts> {
    Ok(CallModel::new(models::Ports {
        requests: config.requests.clone(),
        records: ConductorRecords::new(units.conductor.clone()),
        keys: VaultKeys::new(units.vault.clone(), &config.vault_key),
        providers: RigProviders::new(&config.model_providers, ANSWER_LIMITS)?,
    })
    .with_answer_time(config.model_call_time))
}

/// One client per unit `config` names, each trusting only the authority in its file.
fn units(config: &Config) -> anyhow::Result<Units> {
    let authority = Authority::read(&config.authority)?;
    let reach = |base: &str| Link::internal(base, &authority);
    Ok(Units {
        conductor: reach(&config.conductor_url)?.with_key(&config.conductor_key),
        vault: reach(&config.vault_url)?,
    })
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let config = Config::read(&::config::environment())?;
    let identity = Identity::read(&config.tls.certificate, &config.tls.key)?;
    let units = units(&config)?;
    let ports = calls::Ports {
        requests: config.requests.clone(),
        recorder: ConductorRecorder::new(units.conductor.clone()),
        credentials: VaultCredentials::new(units.vault.clone(), &config.vault_key),
        external: Connectors::new(&config.connectors)?,
    };
    let oidc_ports = oidc::Ports {
        requests: config.requests.clone(),
        sites: ProviderLinks::new(&config.providers)?,
        secrets: VaultSecrets::new(units.vault.clone(), &config.vault_key),
        clock: Box::new(SystemClock::new()) as Box<dyn oidc::Clock>,
    };
    let oidc = Oidc::new(&config.providers, oidc_ports);
    let models = model_ports(&config, &units)?;
    let listener = TlsListener::new(TcpListener::bind(config.address).await?, &identity);
    let outbound = outbound_api(oidc, models, config.caller);
    axum::serve(listener, call_api(ports).merge(outbound)).await?;
    Ok(())
}
