pub mod hpke;
pub mod http;
pub mod openbao;
pub mod postgres;

use crate::ids::ProjectId;

use self::hpke::Hpke;
use self::openbao::OpenBaoTransit;
use self::postgres::PgKeys;
use super::application::{KeysError, open, project_key};
use super::domain::{ProjectKey, Sealing};

/// Every project's keys: where they are kept, the master key that wraps them, and HPKE.
#[derive(Clone)]
pub struct Keys {
    store: PgKeys,
    master: OpenBaoTransit,
}

impl Keys {
    pub fn new(store: PgKeys, master: OpenBaoTransit) -> Self {
        Self { store, master }
    }

    /// The key of `project`, made on its first ask.
    pub async fn project_key(&self, project: &ProjectId) -> Result<ProjectKey, KeysError> {
        project_key(&self.store, &self.master, &Hpke, project).await
    }

    /// What `sealing` holds, when it is sealed for the current key of `project`.
    pub async fn open(
        &self,
        project: &ProjectId,
        sealing: &Sealing<'_>,
    ) -> Result<Vec<u8>, KeysError> {
        open(&self.store, &self.master, &Hpke, project, sealing).await
    }
}
