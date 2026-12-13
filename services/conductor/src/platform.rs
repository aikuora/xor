//! The stores of conductor's modules, shared by every request handler.

use sqlx::PgPool;

use crate::governance::PgGovernance;
use crate::record::PgRecord;
use crate::runs::PgRuns;
use crate::tenancy::PgTenancy;

#[derive(Clone)]
pub struct Platform {
    pub governance: PgGovernance,
    pub runs: PgRuns,
    pub record: PgRecord,
    pub tenancy: PgTenancy,
}

impl Platform {
    pub fn new(pool: &PgPool) -> Self {
        Self {
            governance: PgGovernance::new(pool.clone()),
            runs: PgRuns::new(pool.clone()),
            record: PgRecord::new(pool.clone()),
            tenancy: PgTenancy::new(pool.clone()),
        }
    }
}
