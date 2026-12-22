//! Each provider's client secret: read before the project is made, so a missing or invalid one
//! makes nothing; then sealed for the project's key with the ticket the platform issues for it, and
//! stored. A secret lives only until it is sealed.

use protocol::{Purpose, sealed_info};

use super::super::domain::{ClientSecret, NewProject};
use super::super::ports::{Files, Operation, Sealer, Secrets};
use super::{Ports, ProjectsError};
use crate::session::Session;

/// Each provider's issuer and its client secret, asked for in the order the providers were given.
pub fn read(
    secrets: &impl Secrets,
    project: &NewProject,
) -> Result<Vec<(String, ClientSecret)>, ProjectsError> {
    project
        .oidc
        .iter()
        .map(|provider| {
            let issuer = provider.issuer.clone();
            let text = secrets
                .client_secret(&issuer)
                .map_err(|error| ProjectsError::Secret {
                    issuer: issuer.clone(),
                    reason: error.0,
                })?;
            let secret = ClientSecret::parse(&text, &issuer)?;
            Ok((issuer, secret))
        })
        .collect()
}

/// Seals and stores each secret for `project`; each provider whose secret was not stored, and why.
pub async fn store(
    ports: &Ports<impl Operation, impl Files, impl Secrets, impl Sealer>,
    session: &Session,
    project: &str,
    secrets: Vec<(String, ClientSecret)>,
) -> Vec<(String, String)> {
    let mut failures = Vec::new();
    for (issuer, secret) in secrets {
        if let Err(reason) = store_one(ports, session, project, &issuer, secret).await {
            failures.push((issuer, reason));
        }
    }
    failures
}

/// The key and a ticket for `issuer`'s secret, the secret sealed with them and dropped, then the
/// sealed bytes stored.
async fn store_one(
    ports: &Ports<impl Operation, impl Files, impl Secrets, impl Sealer>,
    session: &Session,
    project: &str,
    issuer: &str,
    secret: ClientSecret,
) -> Result<(), String> {
    let failed = |error: &dyn std::fmt::Display| error.to_string();
    let sealing = ports
        .operation
        .sealing(session, project, issuer)
        .await
        .map_err(|error| failed(&error))?;
    let info = sealed_info(project, Purpose::OidcClient, issuer, None, &sealing.ticket);
    let sealed = ports
        .sealer
        .seal(&sealing, &info, &secret)
        .map_err(|error| failed(&error))?;
    drop(secret);
    ports
        .operation
        .store_client_secret(session, project, issuer, &sealed)
        .await
        .map_err(|error| failed(&error))
}

/// Which providers' client secrets were not stored, and why, in words.
pub fn not_stored(failures: &[(String, String)]) -> String {
    let each: Vec<String> = failures
        .iter()
        .map(|(issuer, reason)| format!("the client secret of {issuer} was not stored ({reason})"))
        .collect();
    each.join(", and ")
}
