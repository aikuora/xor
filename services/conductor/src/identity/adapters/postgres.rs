//! Identity's store in PostgreSQL. Every value a browser holds is a random value from
//! `gen_random_uuid()`, kept only as its `sha256()`, and every row is found inside its project's
//! row-level security. Times reach the domain as whole seconds since the Unix epoch.

use sqlx::postgres::PgRow;
use sqlx::{PgPool, Postgres, Row, Transaction};

use crate::database::{StoreError, in_project, random as secret, unknown};
use crate::ids::{ActId, InvitationId, PersonId, ProjectId, SessionId, VersionId};

use super::super::domain::{Act, ActKind, ActState, Cookie, Purpose, Target};
use super::super::ports::{
    ActClaim, ApprovalMade, IdentityStore, NewAct, NewSignIn, Person, Session, SignIn, Tokens,
};

/// An unexpired session's columns, then its person's, with its expiry in RFC 3339, found by the
/// random value its cookie holds or by its id; the other is null, and matches nothing.
const SESSION: &str = "SELECT s.id::text, p.id::text, p.issuer, p.subject,
        to_char(s.expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')
    FROM console_session s JOIN person p ON p.id = s.person_id
    WHERE s.expires_at > now()
      AND (s.secret_hash = sha256(convert_to($1, 'UTF8')) OR s.id = $2::uuid)";

type SessionRow = (String, String, String, String, String);

#[derive(Clone)]
pub struct PgIdentity {
    pool: PgPool,
}

impl PgIdentity {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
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

fn id<T>(
    text: Option<String>,
    parse: fn(&str) -> Result<T, crate::ids::NotAnId>,
) -> Result<T, StoreError> {
    let text = text.ok_or_else(|| unknown("a missing id"))?;
    parse(&text).map_err(|error| unknown(&error.0))
}

/// The purpose a sign-in's columns name.
fn purpose(
    name: &str,
    invitation: Option<String>,
    session: Option<String>,
    act: Option<String>,
) -> Result<Purpose, StoreError> {
    match name {
        "redeem" => Ok(Purpose::Redeem(id(invitation, InvitationId::parse)?)),
        "sign_in" => Ok(Purpose::SignIn),
        "reauthenticate" => Ok(Purpose::Reauthenticate {
            session: id(session, SessionId::parse)?,
            act: id(act, ActId::parse)?,
        }),
        other => Err(unknown(other)),
    }
}

fn session((id, person, issuer, subject, expires_at): SessionRow) -> Result<Session, StoreError> {
    Ok(Session {
        id: SessionId::parse(&id).map_err(|error| unknown(&error.0))?,
        person: Person {
            id: PersonId::parse(&person).map_err(|error| unknown(&error.0))?,
            issuer,
            subject,
        },
        expires_at,
    })
}

/// The act a row of `act` keeps: its kind, about what it names; `None` for an act asked before
/// acts named what they are about, which no one can perform.
fn act_of(row: &PgRow) -> Result<Option<Act>, StoreError> {
    let kind: String = row.try_get("kind")?;
    let kind = ActKind::parse(&kind).ok_or_else(|| unknown(&kind))?;
    let version: Option<String> = row.try_get("version")?;
    let hash: Option<String> = row.try_get("hash")?;
    let connector: Option<String> = row.try_get("connector")?;
    let target = match (version, hash, connector) {
        (Some(version), Some(hash), _) => {
            let version = VersionId::parse(&version).map_err(|error| unknown(&error.0))?;
            Target::version(version, &hash)
        }
        (_, _, Some(connector)) => Target::connector(&connector),
        _ => None,
    };
    Ok(target.and_then(|target| kind.about(target)))
}

/// An act as its row keeps it; `None` for an act about nothing.
fn act_state(row: &PgRow) -> Result<Option<ActState>, StoreError> {
    let Some(act) = act_of(row)? else {
        return Ok(None);
    };
    Ok(Some(ActState {
        act,
        ticket: row.try_get("ticket")?,
        created: row.try_get("created")?,
        auth_time: row.try_get("auth_time")?,
        performed: row.try_get("performed")?,
        now: row.try_get("now")?,
    }))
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
        // A used or expired sign-in opens nothing; deleting it keeps the table small.
        sqlx::query("DELETE FROM sign_in WHERE used_at IS NOT NULL OR expires_at <= now()")
            .execute(&mut *transaction)
            .await?;
        let secret = secret(&mut transaction).await?;
        let (invitation, session, act) = match sign_in.purpose {
            Purpose::Redeem(invitation) => (Some(invitation.as_str()), None, None),
            Purpose::SignIn => (None, None, None),
            Purpose::Reauthenticate { session, act } => {
                (None, Some(session.as_str()), Some(act.as_str()))
            }
        };
        sqlx::query(
            "INSERT INTO sign_in (project_id, secret_hash, issuer, state, nonce, verifier, purpose,
                                  invitation_id, session_id, act_id, expires_at)
             VALUES ($1::uuid, sha256(convert_to($2, 'UTF8')), $3, $4, $5, $6, $7, $8::uuid,
                     $9::uuid, $10::uuid, now() + make_interval(secs => $11))",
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
        type Row = (
            String,
            String,
            String,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
        );
        let mut transaction = in_project(&self.pool, &cookie.project).await?;
        let row: Option<Row> = sqlx::query_as(
            "UPDATE sign_in SET used_at = now()
             WHERE secret_hash = sha256(convert_to($1, 'UTF8')) AND state = $2
               AND used_at IS NULL AND expires_at > now()
             RETURNING issuer, nonce, verifier, purpose, invitation_id::text, session_id::text,
                       act_id::text",
        )
        .bind(&cookie.secret)
        .bind(state)
        .fetch_optional(&mut *transaction)
        .await?;
        transaction.commit().await?;
        row.map(
            |(issuer, nonce, verifier, name, invitation, session, act)| {
                Ok(SignIn {
                    issuer,
                    nonce,
                    verifier,
                    purpose: purpose(&name, invitation, session, act)?,
                })
            },
        )
        .transpose()
    }

    async fn person(
        &self,
        project: &ProjectId,
        issuer: &str,
        subject: &str,
    ) -> Result<Person, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        sqlx::query(
            "INSERT INTO person (project_id, issuer, subject) VALUES ($1::uuid, $2, $3)
             ON CONFLICT (project_id, issuer, subject) DO NOTHING",
        )
        .bind(project.as_str())
        .bind(issuer)
        .bind(subject)
        .execute(&mut *transaction)
        .await?;
        let id: String =
            sqlx::query_scalar("SELECT id::text FROM person WHERE issuer = $1 AND subject = $2")
                .bind(issuer)
                .bind(subject)
                .fetch_one(&mut *transaction)
                .await?;
        transaction.commit().await?;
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
        session: &Session,
        act: &Act,
    ) -> Result<NewAct, StoreError> {
        let (version, hash, connector) = match &act.target {
            Target::Version { version, hash } => {
                (Some(version.as_str()), Some(hash.as_str()), None)
            }
            Target::Connector(name) => (None, None, Some(name.as_str())),
        };
        let mut transaction = in_project(&self.pool, project).await?;
        let (id, ticket): (String, Option<String>) = sqlx::query_as(
            "INSERT INTO act (project_id, session_id, person_id, kind, ticket, version_id,
                              manifest_hash, connector)
             VALUES ($1::uuid, $2::uuid, $3::uuid, $4, CASE WHEN $5 THEN gen_random_uuid() END,
                     $6::uuid, decode($7, 'hex'), $8)
             RETURNING id::text, ticket::text",
        )
        .bind(project.as_str())
        .bind(session.id.as_str())
        .bind(session.person.id.as_str())
        .bind(act.kind.as_str())
        .bind(act.kind.has_ticket())
        .bind(version)
        .bind(hash)
        .bind(connector)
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
        session: &SessionId,
        act: &ActId,
    ) -> Result<Option<(ActState, PgActClaim)>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let row = sqlx::query(
            "SELECT kind, ticket::text AS ticket, version_id::text AS version,
                    encode(manifest_hash, 'hex') AS hash, connector,
                    floor(extract(epoch FROM created_at))::bigint AS created,
                    floor(extract(epoch FROM auth_time))::bigint AS auth_time,
                    performed_at IS NOT NULL AS performed,
                    floor(extract(epoch FROM now()))::bigint AS now
             FROM act WHERE id = $1::uuid AND session_id = $2::uuid FOR UPDATE",
        )
        .bind(act.as_str())
        .bind(session.as_str())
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
