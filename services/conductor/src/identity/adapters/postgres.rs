//! Identity's store in PostgreSQL. Every value a browser holds is a random value from
//! `gen_random_uuid()`, kept only as its `sha256()`, and every row is found inside its project's
//! row-level security. Times reach the domain as whole seconds since the Unix epoch.

use sqlx::{PgPool, Postgres, Transaction};

use crate::database::{StoreError, Work, in_project, random as secret, unknown};
use crate::ids::{ActId, PersonId, ProjectId, SessionId, VersionId};

use super::super::domain::{Act, ActState, Cookie, Purpose};
use super::super::ports::{
    ActClaim, ActOf, ApprovalMade, Asker, IdentityStore, NewAct, NewSignIn, Person, Session,
    SignIn, Spend, Tokens,
};
use super::rows::{SessionRow, SignInRow, act_state, session, sign_in, target_columns};

/// An unexpired session's columns, then its person's, with its expiry in RFC 3339, found by the
/// random value its cookie holds or by its id; the other is null, and matches nothing.
const SESSION: &str = "SELECT s.id::text, p.id::text, p.issuer, p.subject,
        to_char(s.expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')
    FROM console_session s JOIN person p ON p.id = s.person_id
    WHERE s.expires_at > now()
      AND (s.secret_hash = sha256(convert_to($1, 'UTF8')) OR s.id = $2::uuid)";

#[derive(Clone)]
pub struct PgIdentity {
    pool: PgPool,
}

impl PgIdentity {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// The pool, for the rest of identity's store.
    pub(super) fn pool(&self) -> &PgPool {
        &self.pool
    }

    async fn find(
        &self,
        project: &ProjectId,
        secret: Option<&str>,
        id: Option<&SessionId>,
    ) -> Result<Option<Session>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let row: Option<SessionRow> = sqlx::query_as(SESSION)
            .bind(secret)
            .bind(id.map(SessionId::as_str))
            .fetch_optional(&mut *transaction)
            .await?;
        row.map(session).transpose()
    }
}

/// An act's row, locked `FOR UPDATE` in its project's transaction until the claim ends.
pub struct PgActClaim {
    transaction: Transaction<'static, Postgres>,
    act: ActId,
}

impl ActClaim for PgActClaim {
    async fn reauthenticated(mut self, auth_time: i64) -> Result<(), StoreError> {
        sqlx::query("UPDATE act SET auth_time = to_timestamp($2) WHERE id = $1::uuid")
            .bind(self.act.as_str())
            .bind(auth_time)
            .execute(&mut *self.transaction)
            .await?;
        self.transaction.commit().await?;
        Ok(())
    }

    async fn perform(mut self) -> Result<(), StoreError> {
        sqlx::query("UPDATE act SET performed_at = now() WHERE id = $1::uuid")
            .bind(self.act.as_str())
            .execute(&mut *self.transaction)
            .await?;
        self.transaction.commit().await?;
        Ok(())
    }

    async fn spend_code(&mut self, spend: &Spend<'_>) -> Result<bool, StoreError> {
        let updated = sqlx::query(
            "UPDATE sign_in SET code_used_at = now()
             WHERE code_hash = sha256(convert_to($1, 'UTF8')) AND act_id = $2::uuid
               AND client_id = $3 AND code_challenge = $4
               AND code_used_at IS NULL AND code_expires_at > now()",
        )
        .bind(spend.code)
        .bind(self.act.as_str())
        .bind(spend.client_id)
        .bind(spend.challenge)
        .execute(&mut *self.transaction)
        .await?;
        Ok(updated.rows_affected() == 1)
    }
}

impl IdentityStore for PgIdentity {
    type Claim = PgActClaim;

    async fn start_sign_in(
        &self,
        project: &ProjectId,
        sign_in: NewSignIn<'_>,
        seconds: u32,
    ) -> Result<String, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        // A used or expired sign-in opens nothing, nor does a code spent or expired; deleting them
        // keeps the table small, and keeps a code its client may still trade.
        sqlx::query(
            "DELETE FROM sign_in WHERE (used_at IS NOT NULL OR expires_at <= now())
               AND (code_hash IS NULL OR code_used_at IS NOT NULL OR code_expires_at <= now())",
        )
        .execute(&mut *transaction)
        .await?;
        let secret = secret(&mut transaction).await?;
        let (invitation, session, act) = match sign_in.purpose {
            Purpose::Redeem(invitation) => (Some(invitation.as_str()), None, None),
            Purpose::SignIn => (None, None, None),
            Purpose::Reauthenticate { session, act } => {
                (None, Some(session.as_str()), Some(act.as_str()))
            }
            Purpose::Act(act) => (None, None, Some(act.as_str())),
        };
        let client = sign_in.client;
        sqlx::query(
            "INSERT INTO sign_in (project_id, secret_hash, issuer, state, nonce, verifier, purpose,
                                  invitation_id, session_id, act_id, expires_at, client_id,
                                  redirect_uri, client_state, code_challenge)
             VALUES ($1::uuid, sha256(convert_to($2, 'UTF8')), $3, $4, $5, $6, $7, $8::uuid,
                     $9::uuid, $10::uuid, now() + make_interval(secs => $11), $12, $13, $14, $15)",
        )
        .bind(project.as_str())
        .bind(&secret)
        .bind(sign_in.issuer)
        .bind(sign_in.state)
        .bind(sign_in.nonce)
        .bind(sign_in.verifier)
        .bind(sign_in.purpose.as_str())
        .bind(invitation)
        .bind(session)
        .bind(act)
        .bind(f64::from(seconds))
        .bind(client.map(|client| client.client_id.as_str()))
        .bind(client.map(|client| client.redirect_uri.as_str()))
        .bind(client.map(|client| client.state.as_str()))
        .bind(client.map(|client| client.challenge.as_str()))
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(secret)
    }

    async fn use_sign_in(
        &self,
        cookie: &Cookie,
        state: &str,
    ) -> Result<Option<SignIn>, StoreError> {
        let mut transaction = in_project(&self.pool, &cookie.project).await?;
        let row: Option<SignInRow> = sqlx::query_as(
            "UPDATE sign_in SET used_at = now()
             WHERE secret_hash = sha256(convert_to($1, 'UTF8')) AND state = $2
               AND used_at IS NULL AND expires_at > now()
             RETURNING id::text, issuer, nonce, verifier, purpose, invitation_id::text,
                       session_id::text, act_id::text, client_id, redirect_uri, client_state,
                       code_challenge",
        )
        .bind(&cookie.secret)
        .bind(state)
        .fetch_optional(&mut *transaction)
        .await?;
        transaction.commit().await?;
        row.map(sign_in).transpose()
    }

    async fn begin(&self, project: &ProjectId) -> Result<Work, StoreError> {
        Work::begin(&self.pool, project).await
    }

    async fn person(
        &self,
        work: &mut Work,
        project: &ProjectId,
        (issuer, subject): (&str, &str),
    ) -> Result<Person, StoreError> {
        sqlx::query(
            "INSERT INTO person (project_id, issuer, subject) VALUES ($1::uuid, $2, $3)
             ON CONFLICT (project_id, issuer, subject) DO NOTHING",
        )
        .bind(project.as_str())
        .bind(issuer)
        .bind(subject)
        .execute(work.connection())
        .await?;
        let id: String =
            sqlx::query_scalar("SELECT id::text FROM person WHERE issuer = $1 AND subject = $2")
                .bind(issuer)
                .bind(subject)
                .fetch_one(work.connection())
                .await?;
        Ok(Person {
            id: PersonId::parse(&id).map_err(|error| unknown(&error.0))?,
            issuer: issuer.to_owned(),
            subject: subject.to_owned(),
        })
    }

    async fn open_session(
        &self,
        project: &ProjectId,
        person: &PersonId,
        tokens: &Tokens,
        seconds: u32,
    ) -> Result<String, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        // An expired session opens nothing, yet would keep the provider's tokens; deleting it
        // keeps them no longer than the session lasts, even for someone who never signs out.
        sqlx::query("DELETE FROM console_session WHERE expires_at <= now()")
            .execute(&mut *transaction)
            .await?;
        let secret = secret(&mut transaction).await?;
        sqlx::query(
            "INSERT INTO console_session
                 (project_id, secret_hash, person_id, id_token, access_token, expires_at)
             VALUES ($1::uuid, sha256(convert_to($2, 'UTF8')), $3::uuid, $4, $5,
                     now() + make_interval(secs => $6))",
        )
        .bind(project.as_str())
        .bind(&secret)
        .bind(person.as_str())
        .bind(&tokens.id_token)
        .bind(tokens.access_token.as_deref())
        .bind(f64::from(seconds))
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(secret)
    }

    async fn session(&self, cookie: &Cookie) -> Result<Option<Session>, StoreError> {
        self.find(&cookie.project, Some(&cookie.secret), None).await
    }

    async fn session_by_id(
        &self,
        project: &ProjectId,
        id: &SessionId,
    ) -> Result<Option<Session>, StoreError> {
        self.find(project, None, Some(id)).await
    }

    async fn end_session(&self, project: &ProjectId, id: &SessionId) -> Result<(), StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        sqlx::query("DELETE FROM console_session WHERE id = $1::uuid")
            .bind(id.as_str())
            .execute(&mut *transaction)
            .await?;
        transaction.commit().await?;
        Ok(())
    }

    async fn create_act(
        &self,
        project: &ProjectId,
        (asker, person): (Asker<'_>, &PersonId),
        act: &Act,
    ) -> Result<NewAct, StoreError> {
        let columns = target_columns(&act.target);
        let (session, token) = match asker {
            Asker::Session(session) => (Some(session.as_str()), None),
            Asker::Token(token) => (None, Some(token.as_str())),
        };
        let mut transaction = in_project(&self.pool, project).await?;
        let (id, ticket): (String, Option<String>) = sqlx::query_as(
            "INSERT INTO act (project_id, session_id, governance_token_id, person_id, kind, ticket,
                              version_id, manifest_hash, connector, provider_kind, app_issuer,
                              app_client_id, review_required)
             VALUES ($1::uuid, $2::uuid, $12::uuid, $3::uuid, $4,
                     CASE WHEN $5 THEN gen_random_uuid() END, $6::uuid, decode($7, 'hex'), $8, $9,
                     $10, $11, $13)
             RETURNING id::text, ticket::text",
        )
        .bind(project.as_str())
        .bind(session)
        .bind(person.as_str())
        .bind(act.kind.as_str())
        .bind(act.kind.has_ticket())
        .bind(columns.version)
        .bind(columns.hash)
        .bind(columns.connector)
        .bind(columns.kind)
        .bind(columns.app.map(|(issuer, _)| issuer))
        .bind(columns.app.map(|(_, client_id)| client_id))
        .bind(token)
        .bind(columns.review)
        .fetch_one(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(NewAct {
            id: ActId::parse(&id).map_err(|error| unknown(&error.0))?,
            act: act.clone(),
            ticket,
        })
    }

    async fn approvals(&self, project: &ProjectId) -> Result<Vec<ApprovalMade>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let rows: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT version_id::text, person_id::text, to_char(performed_at AT TIME ZONE 'UTC',
             'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') FROM act WHERE kind = 'approve_changes'
             AND performed_at IS NOT NULL AND version_id IS NOT NULL ORDER BY performed_at",
        )
        .fetch_all(&mut *transaction)
        .await?;
        let made = |(version, by, at): (String, String, String)| -> Result<_, StoreError> {
            let version = VersionId::parse(&version).map_err(|error| unknown(&error.0))?;
            let by = PersonId::parse(&by).map_err(|error| unknown(&error.0))?;
            Ok(ApprovalMade { version, by, at })
        };
        rows.into_iter().map(made).collect()
    }

    async fn act(
        &self,
        project: &ProjectId,
        of: ActOf<'_>,
        act: &ActId,
    ) -> Result<Option<(ActState, PgActClaim)>, StoreError> {
        // A session finds only its own acts, and a person only those their governance tokens
        // asked; neither is null where the other is.
        let (session, person) = match of {
            ActOf::Session(session) => (Some(session.as_str()), None),
            ActOf::Person(person) => (None, Some(person.as_str())),
        };
        let mut transaction = in_project(&self.pool, project).await?;
        let row = sqlx::query(
            "SELECT kind, ticket::text AS ticket, version_id::text AS version,
                    encode(manifest_hash, 'hex') AS hash, connector, provider_kind,
                    app_issuer, app_client_id, review_required,
                    floor(extract(epoch FROM created_at))::bigint AS created,
                    floor(extract(epoch FROM auth_time))::bigint AS auth_time,
                    performed_at IS NOT NULL AS performed,
                    floor(extract(epoch FROM now()))::bigint AS now
             FROM act WHERE id = $1::uuid
               AND (session_id = $2::uuid
                    OR (person_id = $3::uuid AND governance_token_id IS NOT NULL))
             FOR UPDATE",
        )
        .bind(act.as_str())
        .bind(session)
        .bind(person)
        .fetch_optional(&mut *transaction)
        .await?;
        let Some(state) = row.as_ref().map(act_state).transpose()?.flatten() else {
            return Ok(None);
        };
        let claim = PgActClaim {
            transaction,
            act: act.clone(),
        };
        Ok(Some((state, claim)))
    }
}
