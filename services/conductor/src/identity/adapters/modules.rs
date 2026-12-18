//! Identity's ports to the other modules of conductor, through their public interfaces: tenancy,
//! which knows each project's providers and project admins, and the record.

use crate::database::StoreError;
use crate::ids::{InvitationId, ProjectId};
use crate::record::{PgRecord, record_refused_sign_in, refused_sign_ins};
use crate::tenancy::{
    PgTenancy, SignInRefusal, is_project_admin, open_invitation, redeem, sign_in_client,
    trusted_issuers,
};

use super::super::ports::{ClientRefusal, Refusals, Tenants};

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
        project: &ProjectId,
        invitation: &InvitationId,
        (issuer, subject): (&str, &str),
    ) -> Result<bool, StoreError> {
        redeem(self, project, invitation, issuer, subject).await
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
}
