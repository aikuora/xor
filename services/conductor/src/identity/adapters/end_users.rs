//! The people a project keeps as end users, in PostgreSQL: each found or added by issuer and subject
//! together, with the moment until which every token of theirs stops. Every time is the database's
//! clock in whole seconds; a sign-out's moment is read as the whole second it falls in, so a token
//! issued within that second counts as issued before it. An exchange and a token's check hold the
//! person's row they read until their work ends, so a sign-out is wholly before or after each.

use crate::database::{StoreError, Work, unknown};
use crate::ids::{PersonId, ProjectId};

use super::super::ports::{EndUserRow, EndUserStore, IdentityStore, PersonTokens, Stamp};
use super::postgres::PgIdentity;

/// The whole second a person last signed out in; `NULL` for one who never did.
macro_rules! signed_out {
    () => {
        "floor(extract(epoch FROM NULLIF(tokens_after, '-infinity')))::bigint"
    };
}
/// The longest an exchange waits for the second its token first counts in.
const WAIT_MAX_SECONDS: f64 = 1.0;

impl EndUserStore for PgIdentity {
    async fn begin(&self, project: &ProjectId) -> Result<Work, StoreError> {
        IdentityStore::begin(self, project).await
    }

    async fn now(&self, work: &mut Work) -> Result<i64, StoreError> {
        Ok(
            sqlx::query_scalar("SELECT floor(extract(epoch FROM now()))::bigint")
                .fetch_one(work.connection())
                .await?,
        )
    }

    async fn end_user(
        &self,
        work: &mut Work,
        project: &ProjectId,
        (issuer, subject): (&str, &str),
    ) -> Result<EndUserRow, StoreError> {
        sqlx::query(
            "INSERT INTO person (project_id, issuer, subject) VALUES ($1::uuid, $2, $3)
             ON CONFLICT DO NOTHING",
        )
        .bind(project.as_str())
        .bind(issuer)
        .bind(subject)
        .execute(work.connection())
        .await?;
        let (id, signed_out): (String, Option<i64>) = sqlx::query_as(concat!(
            "SELECT id::text, ",
            signed_out!(),
            " FROM person WHERE issuer = $1 AND subject = $2 FOR SHARE"
        ))
        .bind(issuer)
        .bind(subject)
        .fetch_one(work.connection())
        .await?;
        Ok(EndUserRow {
            id: PersonId::parse(&id).map_err(|error| unknown(&error.0))?,
            signed_out,
        })
    }

    async fn stamp(&self, work: &mut Work, first: i64) -> Result<Stamp, StoreError> {
        sqlx::query(
            "SELECT pg_sleep(least($2::float8,
                 greatest(0, ($1::bigint - extract(epoch FROM clock_timestamp()))::float8)))",
        )
        .bind(first)
        .bind(WAIT_MAX_SECONDS)
        .execute(work.connection())
        .await?;
        let (issued, id): (i64, String) = sqlx::query_as(
            "SELECT floor(extract(epoch FROM clock_timestamp()))::bigint, gen_random_uuid()::text",
        )
        .fetch_one(work.connection())
        .await?;
        Ok(Stamp { issued, id })
    }

    async fn tokens_of(
        &self,
        work: &mut Work,
        person: &PersonId,
    ) -> Result<Option<PersonTokens>, StoreError> {
        let row: Option<(String, Option<i64>, i64)> = sqlx::query_as(concat!(
            "SELECT issuer, ",
            signed_out!(),
            ", floor(extract(epoch FROM now()))::bigint FROM person WHERE id = $1::uuid FOR SHARE"
        ))
        .bind(person.as_str())
        .fetch_optional(work.connection())
        .await?;
        Ok(row.map(|(issuer, signed_out, now)| PersonTokens {
            issuer,
            signed_out,
            now,
        }))
    }

    async fn sign_out(
        &self,
        work: &mut Work,
        (person, issuer): (&PersonId, &str),
    ) -> Result<bool, StoreError> {
        let signed_out = sqlx::query(
            "UPDATE person SET tokens_after = greatest(tokens_after, clock_timestamp())
             WHERE id = $1::uuid AND issuer = $2",
        )
        .bind(person.as_str())
        .bind(issuer)
        .execute(work.connection())
        .await?
        .rows_affected();
        Ok(signed_out == 1)
    }
}
