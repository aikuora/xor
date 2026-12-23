//! The stores of conductor's modules, `vault` and `egress`, sessions' turns and the sessions a
//! run's end moves, the open streams of sessions and of the event feed, and what the operator
//! configured: the platform's address, the issuers a project may trust and the team issuer,
//! platform tokens, governance clients and their tokens, the engine's own key, signed requests and
//! approvals, shared by every request handler.

use std::sync::Arc;

use sqlx::PgPool;

use crate::agents::{EgressModels, PgAgents, SessionTurns, Streams};
use crate::callers::Callers;
use crate::credentials::PgCredentials;
use crate::deploys::PgDeploys;
use crate::events::{Feeds, PgEvents};
use crate::governance::{ApprovalLifetime, PgGovernance};
use crate::identity::{Address, EgressApi, EngineKey, Governing, PgIdentity, Signing};
use crate::metering::PgMetering;
use crate::record::{PgRecord, Turns};
use crate::requests::Requests;
use crate::runs::{PgRuns, Sessions};
use crate::tenancy::{Issuers, PgTenancy, Provider};
use crate::trees::PgTrees;
use crate::vault::VaultApi;

#[derive(Clone)]
pub struct Platform {
    pub governance: PgGovernance,
    pub trees: PgTrees,
    pub runs: PgRuns,
    pub record: PgRecord,
    pub tenancy: PgTenancy,
    pub deploys: PgDeploys,
    pub identity: PgIdentity,
    pub credentials: PgCredentials,
    pub metering: PgMetering,
    pub agents: PgAgents,
    pub events: PgEvents,
    /// This replica's open session streams.
    pub streams: Streams,
    /// This replica's open streams of the event feed.
    pub feeds: Feeds,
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
    /// The platform's address as a browser and a governance client reach it: the issuer of the
    /// tokens it signs, and the base of their audiences and of the sign-in's callback.
    pub address: Address,
    /// The issuers a project may trust when it is made.
    pub issuers: Issuers,
    /// The keys platform tokens are signed with, and how long each lasts.
    pub signing: Signing,
    /// The governance clients the installer registered, and how long each governance token lasts;
    /// the platform tokens' keys sign them.
    pub governing: Governing,
    /// The engine's own key, which signs its client assertions at the team issuer.
    pub engine: EngineKey,
    /// The keys signed requests are signed and checked with.
    pub requests: Requests,
    /// How long an approval waits for its answer.
    pub approvals: ApprovalLifetime,
    /// Who may call the internal APIs, each route only its own caller.
    pub callers: Callers,
}

/// The other units conductor asks.
pub struct Units {
    pub vault: VaultApi,
    pub egress: EgressApi,
    pub models: EgressModels,
}

/// What the operator configured: the platform's address, the issuers a project may trust and
/// the team issuer, how platform tokens and signed requests are signed, the governance clients and
/// how long their tokens last, the engine's own key, how long an approval waits, and the keys of
/// the internal APIs' callers.
pub struct Configured {
    pub address: Address,
    pub issuers: Issuers,
    pub team: Option<Provider>,
    pub engine: EngineKey,
    pub signing: Signing,
    pub governing: Governing,
    pub requests: Requests,
    pub approvals: ApprovalLifetime,
    pub callers: Callers,
}

impl Platform {
    pub fn new(pool: &PgPool, units: Units, configured: Configured) -> Self {
        Self {
            governance: PgGovernance::new(pool.clone()),
            trees: PgTrees,
            runs: PgRuns::new(pool.clone()),
            record: PgRecord::new(pool.clone()),
            tenancy: PgTenancy::new(pool.clone()).with_team(configured.team),
            deploys: PgDeploys::new(pool.clone()),
            identity: PgIdentity::new(pool.clone()),
            credentials: PgCredentials::new(pool.clone()),
            metering: PgMetering::new(pool.clone()),
            agents: PgAgents::new(pool.clone()),
            events: PgEvents::new(pool.clone()),
            streams: Streams::new(pool.clone()),
            feeds: Feeds::new(pool.clone()),
            turns: Arc::new(SessionTurns),
            sessions: Arc::new(SessionTurns),
            vault: units.vault,
            egress: units.egress,
            models: units.models,
            address: configured.address,
            issuers: configured.issuers,
            signing: configured.signing,
            governing: configured.governing,
            engine: configured.engine,
            requests: configured.requests,
            approvals: configured.approvals,
            callers: configured.callers,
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
    use crate::governance::ApprovalLifetime;
    use crate::identity::testing::key_line;
    use crate::identity::{
        Address, EgressApi, EngineKey, Governing, Signing, TokenKeys, read_clients,
    };
    use crate::record::ModelCallTime;
    use crate::requests::Requests;
    use crate::tenancy::{Issuers, Provider};
    use crate::vault::VaultApi;

    use super::{Configured, Platform, Units};

    /// The platform's address in tests.
    pub const ORIGIN: &str = "https://xor.acme.example";
    /// The governance clients tests sign in through: a browser's at its own origin, and a native
    /// one listening on the loopback.
    pub const CLIENTS: &str = r#"[
        {"id": "admin-web", "redirect_uris": ["https://admin.acme.example/signed-in"],
         "origins": ["https://admin.acme.example"]},
        {"id": "xor-cli", "redirect_uris": ["http://127.0.0.1/callback"]}
    ]"#;
    /// An address nothing listens at.
    const NOWHERE: &str = "http://127.0.0.1:1";
    /// The key of conductor's pair with `egress` in tests, which a fake `egress` checks.
    pub const OUTBOUND_KEY: &str = "conductor-outbound-key";
    /// The team issuer in tests, and the engine's client id there.
    pub const TEAM_ISSUER: &str = "https://team.acme.example";
    pub const TEAM_CLIENT: &str = "xor";

    /// The platform's address in tests, as a browser reaches it.
    pub fn address() -> Address {
        Address::new(ORIGIN.to_owned())
    }

    /// A client of the in-process fake at `base`, on the loopback.
    pub fn local(base: &str) -> link::Link {
        link::Link::new(base).unwrap()
    }

    /// conductor with `vault` and `egress` at the given bases, or nowhere, signing requests with a
    /// key made for the test.
    pub fn with(pool: &PgPool, vault: Option<VaultApi>, egress: Option<&str>) -> Platform {
        with_requests(pool, (vault, egress), crate::requests::testing::requests())
    }

    /// conductor with `vault` and `egress` at the given bases, or nowhere, signing requests with
    /// `requests`.
    pub fn with_requests(
        pool: &PgPool,
        (vault, egress): (Option<VaultApi>, Option<&str>),
        requests: Requests,
    ) -> Platform {
        with_engine(pool, (vault, egress), requests, (None, engine()))
    }

    /// The engine's own key, made for one test.
    pub fn engine() -> EngineKey {
        EngineKey::read(&protocol::testing::key_line().unwrap()).unwrap()
    }

    /// The tests' team issuer, with the engine's client id there.
    pub fn team() -> Provider {
        Provider {
            issuer: TEAM_ISSUER.to_owned(),
            client_id: TEAM_CLIENT.to_owned(),
        }
    }

    /// conductor as `with_requests` makes it, on an engine whose team issuer is `team`, or none,
    /// with `engine` as its own key.
    pub fn with_engine(
        pool: &PgPool,
        (vault, egress): (Option<VaultApi>, Option<&str>),
        requests: Requests,
        (team, engine): (Option<Provider>, EngineKey),
    ) -> Platform {
        let egress = egress.unwrap_or(NOWHERE);
        let units = Units {
            vault: vault.unwrap_or_else(|| VaultApi::new(local(NOWHERE), "unused-key")),
            egress: EgressApi::new(
                local(egress).with_key(OUTBOUND_KEY),
                requests.clone(),
                engine.clone(),
            ),
            models: EgressModels::new(
                local(egress).with_key(OUTBOUND_KEY),
                ModelCallTime::default(),
                requests.clone(),
            ),
        };
        let configured = Configured {
            address: address(),
            issuers: Issuers::Https,
            team,
            engine,
            signing: signing(),
            governing: governing(),
            requests,
            approvals: ApprovalLifetime::default(),
            callers: crate::callers::testing::callers(),
        };
        Platform::new(pool, units, configured)
    }

    /// The tests' governance clients, whose tokens last the default lifetime.
    pub fn governing() -> Governing {
        Governing {
            clients: read_clients(CLIENTS).unwrap(),
            lifetime: crate::identity::TokenLifetime::default(),
        }
    }

    /// Platform tokens signed with a key made for one test, lasting the default lifetime.
    pub fn signing() -> Signing {
        Signing {
            keys: TokenKeys::read(&key_line()).unwrap(),
            lifetime: crate::identity::TokenLifetime::default(),
        }
    }
}
