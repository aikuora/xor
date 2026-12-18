//! The stores of conductor's modules, and `vault`, shared by every request handler.

use sqlx::PgPool;

use crate::deploys::PgDeploys;
use crate::governance::PgGovernance;
use crate::record::PgRecord;
use crate::runs::PgRuns;
use crate::tenancy::{PgTenancy, VaultApi};

#[derive(Clone)]
pub struct Platform {
    pub governance: PgGovernance,
    pub runs: PgRuns,
    pub record: PgRecord,
    pub tenancy: PgTenancy,
    pub deploys: PgDeploys,
    /// The credential store, asked with conductor's service key.
    pub vault: VaultApi,
}

impl Platform {
    pub fn new(pool: &PgPool, vault: VaultApi) -> Self {
        Self {
            governance: PgGovernance::new(pool.clone()),
            runs: PgRuns::new(pool.clone()),
            record: PgRecord::new(pool.clone()),
            tenancy: PgTenancy::new(pool.clone()),
            deploys: PgDeploys::new(pool.clone()),
            vault,
        }
    }
}

/// conductor's stores with a `vault` nothing reaches, for the tests whose routes never ask it.
#[cfg(test)]
pub fn without_vault(pool: &PgPool) -> Platform {
    let vault = VaultApi::new("http://127.0.0.1:1", "unused-key").unwrap();
    Platform::new(pool, vault)
}
