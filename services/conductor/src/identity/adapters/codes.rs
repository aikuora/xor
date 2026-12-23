//! Governance clients' one-time codes and governance tokens' rows in PostgreSQL. A code is kept
//! only as its `sha256()`, on the row of the sign-in it was sent for, and a token's row holds no
//! token. Every row is found inside its project's row-level security, and every time is the
//! database's.

use crate::database::{StoreError, in_project, unknown};
use crate::ids::{ActId, GovernanceTokenId, PersonId, ProjectId};

use super::super::ports::{
    AskedAct, Counting, GovernanceStore, KeptToken, NewCode, NewToken, Person, Spend, Spent,
};
use super::postgres::PgIdentity;

/// A person's columns: their id, issuer and subject.
type PersonRow = (String, String, String);

fn person((id, issuer, subject): PersonRow) -> Result<Person, StoreError> {
    Ok(Person {
        id: PersonId::parse(&id).map_err(|error| unknown(&error.0))?,
        issuer,
        subject,
    })
}

impl GovernanceStore for PgIdentity {
    async fn issue_code(&self, project: &ProjectId, code: NewCode<'_>) -> Result<(), StoreError> {
        let mut transaction = in_project(self.pool(), project).await?;
        // A provider that does not say when the person authenticated is taken to have just now.
        sqlx::query(
            "UPDATE sign_in SET code_hash = sha256(convert_to($2, 'UTF8')),
                                code_expires_at = now() + make_interval(secs => $3),
                                person_id = $4::uuid,
                                auth_time = COALESCE(to_timestamp($5), now())
             WHERE id = $1::uuid AND client_id IS NOT NULL AND code_hash IS NULL",
        )
        .bind(code.sign_in)
        .bind(code.code)
        .bind(f64::from(super::super::domain::CODE_SECONDS))
        .bind(code.person.as_str())
        .bind(code.auth_time)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(())
    }

    async fn spend_code(
        &self,
        project: &ProjectId,
        spend: &Spend<'_>,
    ) -> Result<Option<Spent>, StoreError> {
        type Row = (String, String, String, i64);
        let mut transaction = in_project(self.pool(), project).await?;
        // An act's code is spent only by performing its act, never traded for a token.
        let row: Option<Row> = sqlx::query_as(
            "WITH spent AS (
                 UPDATE sign_in SET code_used_at = now()
                 WHERE code_hash = sha256(convert_to($1, 'UTF8')) AND client_id = $2
                   AND redirect_uri = $3 AND code_challenge = $4 AND purpose <> 'reauthenticate'
                   AND code_used_at IS NULL AND code_expires_at > now()
                 RETURNING person_id, auth_time)
             SELECT p.id::text, p.issuer, p.subject,
                    floor(extract(epoch FROM s.auth_time))::bigint
             FROM spent s JOIN person p ON p.id = s.person_id",
        )
        .bind(spend.code)
        .bind(spend.client_id)
        .bind(spend.redirect_uri)
        .bind(spend.challenge)
        .fetch_optional(&mut *transaction)
        .await?;
        transaction.commit().await?;
        row.map(|(id, issuer, subject, auth_time)| {
            Ok(Spent {
                person: person((id, issuer, subject))?,
                auth_time,
            })
        })
        .transpose()
    }

    async fn issue_token(
        &self,
        project: &ProjectId,
        token: &NewToken<'_>,
    ) -> Result<KeptToken, StoreError> {
        let mut transaction = in_project(self.pool(), project).await?;
        // A row that expired over a day ago answers no request; deleting it keeps the table small.
        sqlx::query("DELETE FROM governance_token WHERE expires_at < now() - interval '1 day'")
            .execute(&mut *transaction)
            .await?;
        let (id, issued, expires): (String, i64, i64) = sqlx::query_as(
            "INSERT INTO governance_token
                 (project_id, person_id, client_id, auth_time, issued_at, expires_at)
             VALUES ($1::uuid, $2::uuid, $3, to_timestamp($4), now(),
                     now() + make_interval(secs => $5))
             RETURNING id::text, floor(extract(epoch FROM issued_at))::bigint,
                       floor(extract(epoch FROM expires_at))::bigint",
        )
        .bind(project.as_str())
        .bind(token.person.as_str())
        .bind(token.client_id)
        .bind(token.auth_time)
        .bind(f64::from(token.seconds))
        .fetch_one(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(KeptToken {
            id: GovernanceTokenId::parse(&id).map_err(|error| unknown(&error.0))?,
            issued,
            expires,
        })
    }

    async fn counting(
        &self,
        project: &ProjectId,
        (id, person_id, client_id): (&GovernanceTokenId, &PersonId, &str),
    ) -> Result<Option<Counting>, StoreError> {
        type Row = (String, String, String, String);
        let mut transaction = in_project(self.pool(), project).await?;
        let row: Option<Row> = sqlx::query_as(
            "SELECT p.id::text, p.issuer, p.subject,
                    to_char(t.expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')
             FROM governance_token t JOIN person p ON p.id = t.person_id
             WHERE t.id = $1::uuid AND t.person_id = $2::uuid AND t.client_id = $3
               AND t.ended_at IS NULL AND t.expires_at > now()",
        )
        .bind(id.as_str())
        .bind(person_id.as_str())
        .bind(client_id)
        .fetch_optional(&mut *transaction)
        .await?;
        row.map(|(id, issuer, subject, expires_at)| {
            Ok(Counting {
                person: person((id, issuer, subject))?,
                expires_at,
            })
        })
        .transpose()
    }

    async fn end_tokens(
        &self,
        project: &ProjectId,
        person: &PersonId,
        only: Option<&GovernanceTokenId>,
    ) -> Result<(), StoreError> {
        let mut transaction = in_project(self.pool(), project).await?;
        sqlx::query(
            "UPDATE governance_token SET ended_at = now()
             WHERE person_id = $1::uuid AND ended_at IS NULL
               AND ($2::uuid IS NULL OR id = $2::uuid)",
        )
        .bind(person.as_str())
        .bind(only.map(GovernanceTokenId::as_str))
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(())
    }

    async fn asked_act(
        &self,
        project: &ProjectId,
        act: &ActId,
    ) -> Result<Option<AskedAct>, StoreError> {
        type Row = (String, String, String, String);
        let mut transaction = in_project(self.pool(), project).await?;
        let row: Option<Row> = sqlx::query_as(
            "SELECT p.id::text, p.issuer, p.subject, t.client_id
             FROM act a JOIN person p ON p.id = a.person_id
                        JOIN governance_token t ON t.id = a.governance_token_id
             WHERE a.id = $1::uuid AND a.performed_at IS NULL",
        )
        .bind(act.as_str())
        .fetch_optional(&mut *transaction)
        .await?;
        row.map(|(id, issuer, subject, client_id)| {
            Ok(AskedAct {
                person: person((id, issuer, subject))?,
                client_id,
            })
        })
        .transpose()
    }
}
