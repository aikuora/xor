//! Tenancy's store in PostgreSQL. Every secret is a random value from `gen_random_uuid()`, kept only
//! as its `sha256()`; the operator's credential lives in a table no project can read, and every
//! other row inside its project's row-level security. A ticket to seal a client secret is such a
//! random value too, kept as it is, since it opens nothing: `vault` keeps every ticket it spent.

use sqlx::{PgConnection, PgPool, Postgres, Transaction};

use crate::database::{StoreError, Work, in_project, random as secret, unknown};
use crate::ids::{InvitationId, OperatorId, PersonId, ProjectId};

use super::super::domain::{
    App, AppRefusal, AppSecret, NewProject, Provider, ProviderClient, SecretState,
};
use super::super::ports::{Claim, Created, DeployCredential, TenancyStore};
use super::apps;
use super::team::{self, INVITED_ROLE};
/// Serializes the making of the first operator, so two first starts make one credential.
const FIRST_OPERATOR_LOCK: &str = "SELECT pg_advisory_xact_lock(hashtext('xor.first_operator'))";

#[derive(Clone)]
pub struct PgTenancy {
    pool: PgPool,
    /// The engine's team issuer, with the engine's client id there; `None` on an engine run alone.
    team: Option<Provider>,
}

impl PgTenancy {
    pub fn new(pool: PgPool) -> Self {
        Self { pool, team: None }
    }

    /// The same store, on an engine whose team issuer is `team`.
    #[must_use]
    pub fn with_team(self, team: Option<Provider>) -> Self {
        Self { team, ..self }
    }
}

/// The invitation of a project's first project admin, as part of its work: the token it opens with,
/// shown once.
async fn invite(work: &mut Work, project: &ProjectId) -> Result<String, StoreError> {
    let token = secret(work.connection()).await?;
    sqlx::query(
        "INSERT INTO invitation (project_id, token_hash, role)
         VALUES ($1::uuid, sha256(convert_to($2, 'UTF8')), $3)",
    )
    .bind(project.as_str())
    .bind(&token)
    .bind(INVITED_ROLE)
    .execute(work.connection())
    .await?;
    Ok(token)
}

/// A trusted provider's row, locked `FOR UPDATE` in its project's transaction until the claim ends.
pub struct PgClaim {
    transaction: Transaction<'static, Postgres>,
    issuer: String,
}

impl Claim for PgClaim {
    async fn issue_ticket(mut self) -> Result<String, StoreError> {
        let ticket: String = sqlx::query_scalar(
            "UPDATE trusted_provider SET secret_ticket = gen_random_uuid()
             WHERE issuer = $1 RETURNING secret_ticket::text",
        )
        .bind(&self.issuer)
        .fetch_one(&mut *self.transaction)
        .await?;
        self.transaction.commit().await?;
        Ok(ticket)
    }

    async fn settle(mut self, stored: bool) -> Result<(), StoreError> {
        sqlx::query(
            "UPDATE trusted_provider
             SET secret_ticket = NULL, client_secret_stored = client_secret_stored OR $2
             WHERE issuer = $1",
        )
        .bind(&self.issuer)
        .bind(stored)
        .execute(&mut *self.transaction)
        .await?;
        self.transaction.commit().await?;
        Ok(())
    }
}

/// The operator that runs the project the caller's transaction is confined to; `None` for no such
/// project.
pub async fn operator_of(connection: &mut PgConnection) -> Result<Option<OperatorId>, StoreError> {
    let id: Option<String> = sqlx::query_scalar("SELECT operator_id::text FROM project")
        .fetch_optional(connection)
        .await?;
    id.map(|id| OperatorId::parse(&id).map_err(|error| unknown(&error.0)))
        .transpose()
}

impl TenancyStore for PgTenancy {
    type Claim = PgClaim;

    async fn make_first_operator(&self) -> Result<Option<String>, StoreError> {
        let mut transaction = self.pool.begin().await?;
        sqlx::query(FIRST_OPERATOR_LOCK)
            .execute(&mut *transaction)
            .await?;
        let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM operator_credential)")
            .fetch_one(&mut *transaction)
            .await?;
        if exists {
            return Ok(None);
        }
        let secret = secret(&mut transaction).await?;
        sqlx::query(
            "INSERT INTO operator_credential (secret_hash) VALUES (sha256(convert_to($1, 'UTF8')))",
        )
        .bind(&secret)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(Some(secret))
    }

    async fn operator(&self, secret: &str) -> Result<Option<OperatorId>, StoreError> {
        let id: Option<String> = sqlx::query_scalar(
            "SELECT id::text FROM operator_credential WHERE secret_hash = sha256(convert_to($1, 'UTF8'))",
        )
        .bind(secret)
        .fetch_optional(&self.pool)
        .await?;
        id.map(|id| OperatorId::parse(&id).map_err(|error| unknown(&error.0)))
            .transpose()
    }

    async fn create_project(
        &self,
        operator: &OperatorId,
        project: &NewProject,
    ) -> Result<(Work, Created), StoreError> {
        let id: String = sqlx::query_scalar("SELECT gen_random_uuid()::text")
            .fetch_one(&self.pool)
            .await?;
        let id = ProjectId::parse(&id).map_err(|error| unknown(&error.0))?;
        let mut work = Work::begin(&self.pool, &id).await?;
        sqlx::query(
            "INSERT INTO project (project_id, operator_id, name, team)
             VALUES ($1::uuid, $2::uuid, $3, $4)",
        )
        .bind(id.as_str())
        .bind(operator.as_str())
        .bind(&project.name)
        .bind(project.team)
        .execute(work.connection())
        .await?;
        let (issuers, client_ids): (Vec<&str>, Vec<&str>) = project
            .providers
            .iter()
            .map(|provider| (provider.issuer.as_str(), provider.client_id.as_str()))
            .unzip();
        sqlx::query(
            "INSERT INTO trusted_provider (project_id, issuer, client_id)
             SELECT $1::uuid, issuer, client_id FROM unnest($2::text[], $3::text[])
                 AS provider (issuer, client_id)",
        )
        .bind(id.as_str())
        .bind(&issuers)
        .bind(&client_ids)
        .execute(work.connection())
        .await?;
        let invitation_token = if project.team {
            None
        } else {
            Some(invite(&mut work, &id).await?)
        };
        let created = Created {
            project: id,
            invitation_token,
        };
        Ok((work, created))
    }

    async fn made_by(
        &self,
        project: &ProjectId,
        operator: &OperatorId,
    ) -> Result<bool, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        Ok(
            sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM project WHERE operator_id = $1::uuid)",
            )
            .bind(operator.as_str())
            .fetch_one(&mut *transaction)
            .await?,
        )
    }

    async fn make_deploy_credential(
        &self,
        project: &ProjectId,
        seconds: i32,
    ) -> Result<(Work, DeployCredential), StoreError> {
        let mut work = Work::begin(&self.pool, project).await?;
        let secret = secret(work.connection()).await?;
        let expires_at: String = sqlx::query_scalar(
            "INSERT INTO deploy_credential (project_id, secret_hash, expires_at)
             VALUES ($1::uuid, sha256(convert_to($2, 'UTF8')), now() + make_interval(secs => $3))
             RETURNING to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')",
        )
        .bind(project.as_str())
        .bind(&secret)
        .bind(f64::from(seconds))
        .fetch_one(work.connection())
        .await?;
        Ok((work, DeployCredential { secret, expires_at }))
    }

    async fn deploy_credential_valid(
        &self,
        project: &ProjectId,
        secret: &str,
    ) -> Result<bool, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM deploy_credential
                            WHERE secret_hash = sha256(convert_to($1, 'UTF8')) AND expires_at > now())",
        )
        .bind(secret)
        .fetch_one(&mut *transaction)
        .await?)
    }

    async fn project_name(&self, project: &ProjectId) -> Result<Option<String>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        Ok(sqlx::query_scalar("SELECT name FROM project")
            .fetch_optional(&mut *transaction)
            .await?)
    }

    async fn project_admins(&self, project: &ProjectId) -> Result<u32, StoreError> {
        team::admins(&self.pool, project).await
    }

    async fn claim(
        &self,
        project: &ProjectId,
        issuer: &str,
    ) -> Result<Option<(SecretState, PgClaim)>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let row: Option<(Option<String>, bool)> = sqlx::query_as(
            "SELECT secret_ticket::text, client_secret_stored FROM trusted_provider
             WHERE issuer = $1 FOR UPDATE",
        )
        .bind(issuer)
        .fetch_optional(&mut *transaction)
        .await?;
        Ok(row.map(|(ticket, stored)| {
            let claim = PgClaim {
                transaction,
                issuer: issuer.to_owned(),
            };
            (SecretState { ticket, stored }, claim)
        }))
    }

    async fn client(
        &self,
        project: &ProjectId,
        issuer: &str,
    ) -> Result<Option<ProviderClient>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let row: Option<(Option<String>, bool)> = sqlx::query_as(
            "SELECT client_id, client_secret_stored FROM trusted_provider WHERE issuer = $1",
        )
        .bind(issuer)
        .fetch_optional(&mut *transaction)
        .await?;
        Ok(row.map(|(client_id, secret_stored)| ProviderClient {
            client_id,
            secret_stored,
        }))
    }

    async fn issuers(&self, project: &ProjectId) -> Result<Vec<String>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        Ok(
            sqlx::query_scalar("SELECT issuer FROM trusted_provider ORDER BY issuer")
                .fetch_all(&mut *transaction)
                .await?,
        )
    }

    async fn open_invitation(
        &self,
        project: &ProjectId,
        token: &str,
    ) -> Result<Option<InvitationId>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let id: Option<String> = sqlx::query_scalar(
            "SELECT id::text FROM invitation
             WHERE token_hash = sha256(convert_to($1, 'UTF8')) AND role = $2
               AND NOT EXISTS (SELECT 1 FROM project_admin WHERE invitation_id = invitation.id)",
        )
        .bind(token)
        .bind(INVITED_ROLE)
        .fetch_optional(&mut *transaction)
        .await?;
        id.map(|id| InvitationId::parse(&id).map_err(|error| unknown(&error.0)))
            .transpose()
    }

    async fn redeem(
        &self,
        work: &mut Work,
        project: &ProjectId,
        invitation: &InvitationId,
        (issuer, subject): (&str, &str),
    ) -> Result<bool, StoreError> {
        let redeemed = sqlx::query(
            "INSERT INTO project_admin (project_id, invitation_id, issuer, subject)
             VALUES ($1::uuid, $2::uuid, $3, $4) ON CONFLICT DO NOTHING",
        )
        .bind(project.as_str())
        .bind(invitation.as_str())
        .bind(issuer)
        .bind(subject)
        .execute(work.connection())
        .await?
        .rows_affected();
        Ok(redeemed == 1)
    }

    async fn is_project_admin(
        &self,
        project: &ProjectId,
        person: (&str, &str),
    ) -> Result<bool, StoreError> {
        team::is_admin(&self.pool, project, person).await
    }

    async fn is_team(&self, project: &ProjectId) -> Result<bool, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        team::is_team(&mut transaction).await
    }

    fn team_issuer(&self) -> Option<&Provider> {
        self.team.as_ref()
    }

    async fn keep_claim(
        &self,
        work: &mut Work,
        person: (&str, &str),
        names: bool,
    ) -> Result<(), StoreError> {
        team::keep_claim(work, person, names).await
    }

    async fn add_app(
        &self,
        work: &mut Work,
        project: &ProjectId,
        app: (&str, &str),
        person: &PersonId,
    ) -> Result<Result<String, AppRefusal>, StoreError> {
        apps::add(work, project, app, person).await
    }

    async fn remove_app(
        &self,
        work: &mut Work,
        project: &ProjectId,
        app: (&str, &str),
    ) -> Result<bool, StoreError> {
        apps::remove(work, project, app).await
    }

    async fn apps(&self, project: &ProjectId) -> Result<Vec<App>, StoreError> {
        apps::listed(&self.pool, project).await
    }

    async fn app_secrets(
        &self,
        work: &mut Work,
        project: &ProjectId,
        presented: (&str, &str),
    ) -> Result<Vec<AppSecret>, StoreError> {
        apps::secrets(work, project, presented).await
    }

    async fn app_added(
        &self,
        work: &mut Work,
        project: &ProjectId,
        app: (&str, &str),
    ) -> Result<Option<i64>, StoreError> {
        apps::added(work, project, app).await
    }
}
