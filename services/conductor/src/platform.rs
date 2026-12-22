//! The stores of conductor's modules, `vault` and `egress`, sessions' turns and the sessions a
//! run's end moves, and what the operator configured for `console` and for the issuers a project
//! may trust, shared by every request handler.

use std::sync::Arc;

use sqlx::PgPool;

use crate::agents::{EgressModels, PgAgents, SessionTurns, Streams};
use crate::credentials::PgCredentials;
use crate::deploys::PgDeploys;
use crate::governance::PgGovernance;
use crate::identity::{Console, EgressApi, PgIdentity};
use crate::metering::PgMetering;
use crate::record::{PgRecord, Turns};
use crate::runs::{PgRuns, Sessions};
use crate::tenancy::{Issuers, PgTenancy};
use crate::vault::VaultApi;

#[derive(Clone)]
pub struct Platform {
    pub governance: PgGovernance,
    pub runs: PgRuns,
    pub record: PgRecord,
    pub tenancy: PgTenancy,
    pub deploys: PgDeploys,
    pub identity: PgIdentity,
    pub credentials: PgCredentials,
    pub metering: PgMetering,
    pub agents: PgAgents,
    /// This replica's open session streams.
    pub streams: Streams,
    /// Sessions' turns, which the record asks before a model call leaves.
    pub turns: Arc<dyn Turns>,
    /// The sessions a run's end moves.
    pub sessions: Arc<dyn Sessions>,
    /// The credential store, asked with conductor's service key.
    pub vault: VaultApi,
    /// The only way to the OIDC providers.
    pub egress: EgressApi,
    /// The only way to the models.
    pub models: EgressModels,
    /// Where `console` is served and how long its sessions last.
    pub console: Console,
    /// The issuers a project may trust when it is made.
    pub issuers: Issuers,
}

/// The other units conductor asks.
pub struct Units {
    pub vault: VaultApi,
    pub egress: EgressApi,
    pub models: EgressModels,
}

impl Platform {
    pub fn new(pool: &PgPool, units: Units, console: Console, issuers: Issuers) -> Self {
        Self {
            governance: PgGovernance::new(pool.clone()),
            runs: PgRuns::new(pool.clone()),
            record: PgRecord::new(pool.clone()),
            tenancy: PgTenancy::new(pool.clone()),
            deploys: PgDeploys::new(pool.clone()),
            identity: PgIdentity::new(pool.clone()),
            credentials: PgCredentials::new(pool.clone()),
            metering: PgMetering,
            agents: PgAgents::new(pool.clone()),
            streams: Streams::new(pool.clone()),
            turns: Arc::new(SessionTurns),
            sessions: Arc::new(SessionTurns),
            vault: units.vault,
            egress: units.egress,
            models: units.models,
            console,
            issuers,
        }
    }
}

/// conductor's stores with a `vault` nothing reaches, for the tests whose routes never ask it.
#[cfg(test)]
pub fn without_vault(pool: &PgPool) -> Platform {
    testing::with(pool, None, None)
}

#[cfg(test)]
pub mod testing {
    //! conductor's stores with the units a test gives, or units nothing reaches.

    use sqlx::PgPool;

    use crate::agents::EgressModels;
    use crate::identity::{Address, Console, EgressApi, Lifetime};
    use crate::record::ModelCallTime;
    use crate::tenancy::Issuers;
    use crate::vault::VaultApi;

    use super::{Platform, Units};

    /// The platform's address in tests.
    pub const ORIGIN: &str = "https://xor.acme.example";
    /// An address nothing listens at.
    const NOWHERE: &str = "http://127.0.0.1:1";

    pub fn console(lifetime: Lifetime) -> Console {
        Console {
            address: Address::new(ORIGIN.to_owned()),
            lifetime,
        }
    }

    /// conductor with `vault` and `egress` at the given bases, or nowhere.
    pub fn with(pool: &PgPool, vault: Option<VaultApi>, egress: Option<&str>) -> Platform {
        let units = Units {
            vault: vault.unwrap_or_else(|| VaultApi::new(NOWHERE, "unused-key").unwrap()),
            egress: EgressApi::new(egress.unwrap_or(NOWHERE)).unwrap(),
            models: EgressModels::new(egress.unwrap_or(NOWHERE), ModelCallTime::default()).unwrap(),
        };
        Platform::new(pool, units, console(Lifetime::default()), Issuers::Https)
    }
}
