//! Identity's ports to the other modules of conductor, through their public interfaces: tenancy,
//! which knows each project's providers and project admins, the record, and the modules each act's
//! effect is performed by, which the platform's stores serve together.

use protocol::{ModelProvider, ProjectKey, Sealed};

use crate::credentials::{EntryRefusal, enter, enter_model, revoke, revoke_model};
use crate::database::{StoreError, Work};
use crate::governance::{Approved, ChangesRefusal, approve_changes};
use crate::ids::{InvitationId, PersonId, ProjectId, RevocationId, VersionId};
use crate::platform::Platform;
use crate::record::{EntryKind, PgRecord, record_act, record_refused_sign_in, refused_sign_ins};
use crate::tenancy::{
    PgTenancy, SignInRefusal, is_project_admin, open_invitation, redeem, sign_in_client,
    trusted_issuers,
};
use crate::vault::VaultError;

use super::super::ports::{ClientRefusal, EffectRefusal, Effects, Refusals, Tenants};

impl Tenants for PgTenancy {
    async fn issuers(&self, project: &ProjectId) -> Result<Vec<String>, StoreError> {
        trusted_issuers(self, project).await
    }

    async fn client(&self, project: &ProjectId, issuer: &str) -> Result<String, ClientRefusal> {
        sign_in_client(self, project, issuer)
            .await
            .map_err(|refusal| match refusal {
                SignInRefusal::Untrusted(issuer) => ClientRefusal::Untrusted(issuer),
                SignInRefusal::NotStored(issuer) => ClientRefusal::NotStored(issuer),
                SignInRefusal::Store(error) => ClientRefusal::Store(error),
            })
    }

    async fn open_invitation(
        &self,
        project: &ProjectId,
        token: &str,
    ) -> Result<Option<InvitationId>, StoreError> {
        open_invitation(self, project, token).await
    }

    async fn redeem(
        &self,
        work: &mut Work,
        (project, invitation): (&ProjectId, &InvitationId),
        person: (&str, &str),
    ) -> Result<bool, StoreError> {
        redeem(self, work, project, invitation, person).await
    }

    async fn is_admin(
        &self,
        project: &ProjectId,
        (issuer, subject): (&str, &str),
    ) -> Result<bool, StoreError> {
        is_project_admin(self, project, issuer, subject).await
    }
}

impl Refusals for PgRecord {
    async fn recorded(
        &self,
        project: &ProjectId,
        (issuer, subject): (&str, &str),
        seconds: u32,
    ) -> Result<u32, StoreError> {
        refused_sign_ins(self, project, issuer, subject, seconds).await
    }

    async fn record(
        &self,
        project: &ProjectId,
        (issuer, subject): (&str, &str),
    ) -> Result<(), StoreError> {
        record_refused_sign_in(self, project, issuer, subject).await
    }

    async fn redeemed(
        &self,
        work: &mut Work,
        project: &ProjectId,
        person: &PersonId,
    ) -> Result<(), StoreError> {
        let act = (EntryKind::InvitationRedeemed, person);
        record_act(self, work, project, act, None).await
    }
}

/// Each act's effect, performed by the module it is about.
impl Effects for Platform {
    async fn project_key(&self, project: &ProjectId) -> Result<ProjectKey, VaultError> {
        self.vault.project_key(project).await
    }

    async fn approve(
        &self,
        acting: (&ProjectId, &PersonId),
        (version, hash): (&VersionId, &str),
    ) -> Result<(), EffectRefusal> {
        let approved = Approved {
            version: version.clone(),
            hash: hash.to_owned(),
        };
        approve_changes(&self.governance, &self.deploys, self, acting, &approved)
            .await
            .map_err(|refusal| match refusal {
                ChangesRefusal::Outdated => EffectRefusal::Outdated,
                ChangesRefusal::Store(error) => EffectRefusal::Store(error),
            })
    }

    async fn enter(
        &self,
        acting: (&ProjectId, &PersonId),
        connector: &str,
        sealed: &Sealed,
    ) -> Result<(), EffectRefusal> {
        let ports = (&self.credentials, &self.vault, self);
        enter(ports, acting, connector, sealed)
            .await
            .map(drop)
            .map_err(effect)
    }

    async fn revoke(
        &self,
        acting: (&ProjectId, &PersonId),
        connector: &str,
    ) -> Result<RevocationId, EffectRefusal> {
        let ports = (&self.credentials, &self.vault, self);
        revoke(ports, acting, connector).await.map_err(effect)
    }

    async fn enter_model(
        &self,
        acting: (&ProjectId, &PersonId),
        provider: &ModelProvider,
        sealed: &Sealed,
    ) -> Result<(), EffectRefusal> {
        let ports = (&self.credentials, &self.vault, self);
        enter_model(ports, acting, provider, sealed)
            .await
            .map(drop)
            .map_err(effect)
    }

    async fn revoke_model(
        &self,
        acting: (&ProjectId, &PersonId),
        name: &str,
    ) -> Result<RevocationId, EffectRefusal> {
        let ports = (&self.credentials, &self.vault, self);
        revoke_model(ports, acting, name).await.map_err(effect)
    }
}

fn effect(refusal: EntryRefusal) -> EffectRefusal {
    match refusal {
        EntryRefusal::NoCredential => EffectRefusal::NoCredential,
        EntryRefusal::OtherKind => EffectRefusal::OtherKind,
        EntryRefusal::Vault(refused) => EffectRefusal::Vault(refused),
        EntryRefusal::Store(error) => EffectRefusal::Store(error),
    }
}
