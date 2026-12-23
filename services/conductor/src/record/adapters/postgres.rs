//! The record in conductor's PostgreSQL: entries and their content, appended only.

use protocol::{ModelProvider, ProviderKind};
use sqlx::{PgConnection, PgPool};

use crate::database::{Hold, StoreError, Work, in_project, unknown};
use crate::ids::{AgentSessionId, PersonId, ProjectId, RevocationId, RunId, StepId};
use crate::runs::Sent;

use super::super::domain::{EntryKind, ModelCall, SessionStep};
use super::super::ports::{NewEntry, RecordStore, RecordedCall, Vouched};

/// Appends an entry, then, as `ON CONFLICT` says, whatever it does when one it would repeat exists.
macro_rules! insert_entry {
    ($conflict:literal) => {
        concat!(
            "INSERT INTO record_entry
                 (project_id, run_id, kind, connector, method, path, outcome, content_id, issuer,
                  subject, person_id, revocation_id, sequence, session_id, session_step, agent,
                  provider, provider_kind, model, finish, step_id, asked_by, approved_by,
                  tree_version, node)
             VALUES ($1::uuid, $2::uuid, $3, $4, $5, $6, $7, $8, $9, $10, $11::uuid, $12::uuid,
                     $13, $14::uuid, $15, $16, $17, $18, $19, $20, $21::uuid, $22::uuid,
                     $23::uuid, $24, $25) ",
            $conflict,
            " RETURNING id"
        )
    };
}

/// A model call's columns, as the entry `c` keeps them.
macro_rules! model_call_columns {
    () => {
        "c.session_id::text, c.session_step, c.agent, c.provider, c.provider_kind, c.model"
    };
}

/// A model call's columns read back: session, session step, agent, provider, kind, model.
type ModelRow = (String, String, String, String, String, String);

/// A recorded call read back: its entry, run, connector, method and path, whether it is old, and
/// whether it has its outcome.
type CallRow = (i64, String, String, String, String, bool, bool);

#[derive(Clone)]
pub struct PgRecord {
    pub(super) pool: PgPool,
}

impl PgRecord {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

/// Appends `entry` and its content on `connection`, the transaction of whoever commits it, with
/// `insert`, and returns the entry's id; `None` when `insert` did nothing. Content kept for an
/// entry not appended goes with the transaction its caller then drops.
async fn append(
    connection: &mut PgConnection,
    project: &ProjectId,
    (entry, insert): (NewEntry<'_>, &'static str),
) -> Result<Option<i64>, StoreError> {
    let content: Option<i64> = match entry.content {
        Some(body) => Some(
            sqlx::query_scalar(
                "INSERT INTO record_content (project_id, body) VALUES ($1::uuid, $2)
                 RETURNING id",
            )
            .bind(project.as_str())
            .bind(body)
            .fetch_one(&mut *connection)
            .await?,
        ),
        None => None,
    };
    let model = entry.model;
    Ok(sqlx::query_scalar(insert)
        .bind(project.as_str())
        .bind(entry.run.map(RunId::as_str))
        .bind(entry.kind.as_str())
        .bind(entry.endpoint.map(|endpoint| endpoint.connector.as_str()))
        .bind(entry.endpoint.map(|endpoint| endpoint.method.as_str()))
        .bind(entry.endpoint.map(|endpoint| endpoint.path.as_str()))
        .bind(entry.outcome)
        .bind(content)
        .bind(entry.person.map(|person| person.issuer))
        .bind(entry.person.map(|person| person.subject))
        .bind(entry.actor.map(PersonId::as_str))
        .bind(entry.revocation.map(RevocationId::as_str))
        .bind(entry.sequence)
        .bind(model.map(|call| call.session.as_str()))
        .bind(model.map(|call| call.step.as_str()))
        .bind(model.map(|call| call.agent.as_str()))
        .bind(model.map(|call| call.provider.name.as_str()))
        .bind(model.map(|call| call.provider.kind.as_str()))
        .bind(model.map(|call| call.model.as_str()))
        .bind(entry.finish)
        .bind(entry.step.map(StepId::as_str))
        .bind(entry.asked.map(PersonId::as_str))
        .bind(entry.approved_by.map(PersonId::as_str))
        .bind(
            entry
                .tree
                .map(|(version, _)| i32::try_from(version).unwrap_or(i32::MAX)),
        )
        .bind(entry.tree.map(|(_, node)| node))
        .fetch_optional(&mut *connection)
        .await?)
}

/// A model call as its entry keeps it.
fn model_call(
    (session, step, agent, provider, kind, model): ModelRow,
) -> Result<ModelCall, StoreError> {
    Ok(ModelCall {
        session: AgentSessionId::parse(&session).map_err(|error| unknown(&error.0))?,
        step: SessionStep::model(&step).ok_or_else(|| unknown(&step))?,
        agent,
        provider: ModelProvider {
            name: provider,
            kind: ProviderKind::parse(&kind).ok_or_else(|| unknown(&kind))?,
        },
        model,
    })
}

impl RecordStore for PgRecord {
    async fn hold(&self, project: &ProjectId, connector: &str) -> Result<Work, StoreError> {
        let mut work = Work::begin(&self.pool, project).await?;
        work.hold(project, connector, Hold::Shared).await?;
        Ok(work)
    }

    async fn append(&self, project: &ProjectId, entry: NewEntry<'_>) -> Result<i64, StoreError> {
        let mut work = Work::begin(&self.pool, project).await?;
        let id = self.append_in(&mut work, project, entry).await?;
        work.commit().await?;
        Ok(id)
    }

    async fn append_in(
        &self,
        work: &mut Work,
        project: &ProjectId,
        entry: NewEntry<'_>,
    ) -> Result<i64, StoreError> {
        let insert = insert_entry!("");
        append(work.connection(), project, (entry, insert))
            .await?
            .ok_or_else(|| unknown("an entry appended without its id"))
    }

    async fn begin(&self, project: &ProjectId) -> Result<Work, StoreError> {
        Work::begin(&self.pool, project).await
    }

    async fn hold_model(&self, project: &ProjectId, name: &str) -> Result<Work, StoreError> {
        let mut work = Work::begin(&self.pool, project).await?;
        work.hold_model(project, name, Hold::Shared).await?;
        Ok(work)
    }

    async fn append_once(
        &self,
        work: &mut Work,
        project: &ProjectId,
        entry: NewEntry<'_>,
    ) -> Result<Option<i64>, StoreError> {
        let insert = insert_entry!("ON CONFLICT DO NOTHING");
        append(work.connection(), project, (entry, insert)).await
    }

    async fn external_call(
        &self,
        work: &mut Work,
        entry: i64,
    ) -> Result<Option<(RunId, StepId, i32)>, StoreError> {
        let row: Option<(String, String, i32)> = sqlx::query_as(
            "SELECT run_id::text, step_id::text, sequence FROM record_entry
             WHERE id = $1 AND kind = 'external_call' AND step_id IS NOT NULL",
        )
        .bind(entry)
        .fetch_optional(work.connection())
        .await?;
        row.map(|(run, step, sequence)| {
            Ok((
                RunId::parse(&run).map_err(|error| unknown(&error.0))?,
                StepId::parse(&step).map_err(|error| unknown(&error.0))?,
                sequence,
            ))
        })
        .transpose()
    }

    /// Only the answer an entry naming the step keeps; the step belongs to one run, so a run's
    /// replay reads no other run's answers.
    async fn step_answer(
        &self,
        work: &mut Work,
        step: &StepId,
    ) -> Result<Option<String>, StoreError> {
        Ok(sqlx::query_scalar(
            "SELECT c.body FROM record_entry e JOIN record_content c ON c.id = e.content_id
             WHERE e.kind = 'external_call.answered' AND e.step_id = $1::uuid",
        )
        .bind(step.as_str())
        .fetch_optional(work.connection())
        .await?)
    }

    async fn append_uncertain(&self, project: &ProjectId, call: i64) -> Result<(), StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        sqlx::query(
            "INSERT INTO record_entry
                 (project_id, run_id, kind, connector, method, path, sequence, step_id)
             SELECT project_id, run_id, 'external_call.uncertain', connector, method, path,
                    sequence, step_id
             FROM record_entry WHERE id = $1 AND kind = 'external_call'
             ON CONFLICT DO NOTHING",
        )
        .bind(call)
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(())
    }

    async fn model_call_recorded(
        &self,
        work: &mut Work,
        session: &AgentSessionId,
        step: &SessionStep,
    ) -> Result<bool, StoreError> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM record_entry
                            WHERE kind = 'model_call' AND session_id = $1::uuid
                              AND session_step = $2)",
        )
        .bind(session.as_str())
        .bind(step.as_str())
        .fetch_one(work.connection())
        .await?)
    }

    async fn model_call(
        &self,
        work: &mut Work,
        entry: i64,
    ) -> Result<Option<ModelCall>, StoreError> {
        let query = concat!(
            "SELECT ",
            model_call_columns!(),
            " FROM record_entry c WHERE c.id = $1 AND c.kind = 'model_call'"
        );
        let row: Option<ModelRow> = sqlx::query_as(query)
            .bind(entry)
            .fetch_optional(work.connection())
            .await?;
        row.map(model_call).transpose()
    }

    /// Only calls recorded before the revocation's own entry count, as for a connector's calls: a
    /// model call is appended while its work holds the provider's calls shared and the
    /// revocation's entry while its work holds them alone.
    async fn open_model_calls(
        &self,
        project: &ProjectId,
        (provider, revocation): (&ModelProvider, &RevocationId),
        seconds: u32,
    ) -> Result<Vec<(ModelCall, bool)>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let query = concat!(
            "SELECT ",
            model_call_columns!(),
            ", c.recorded_at < clock_timestamp() - make_interval(secs => $4)
             FROM record_entry c
             WHERE c.kind = 'model_call' AND c.provider = $1 AND c.provider_kind = $2
               AND c.id < COALESCE((SELECT min(r.id) FROM record_entry r
                                    WHERE r.revocation_id = $3::uuid
                                      AND r.kind = 'credential.revoked'),
                                   9223372036854775807)
               AND NOT EXISTS (SELECT 1 FROM record_entry o
                               WHERE o.session_id = c.session_id
                                 AND o.session_step = c.session_step
                                 AND o.kind IN ('model_call.answered', 'model_call.failed',
                                                'model_call.uncertain'))
             ORDER BY c.id"
        );
        let rows: Vec<(String, String, String, String, String, String, bool)> =
            sqlx::query_as(query)
                .bind(&provider.name)
                .bind(provider.kind.as_str())
                .bind(revocation.as_str())
                .bind(f64::from(seconds))
                .fetch_all(&mut *transaction)
                .await?;
        transaction.commit().await?;
        rows.into_iter()
            .map(|(session, step, agent, name, kind, model, old)| {
                Ok((model_call((session, step, agent, name, kind, model))?, old))
            })
            .collect()
    }

    async fn hold_refusals(
        &self,
        (project, person): (&ProjectId, &PersonId),
        seconds: u32,
    ) -> Result<(Work, u32), StoreError> {
        let mut work = Work::begin(&self.pool, project).await?;
        work.hold_refusals(project, person).await?;
        // The kinds are written out, as the partial index of refusals names them, so it is used.
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM record_entry
             WHERE kind IN ('approval.refused', 'tool_call.refused', 'session.refused',
                            'external_call.refused')
               AND person_id = $1::uuid AND recorded_at > now() - make_interval(secs => $2)",
        )
        .bind(person.as_str())
        .bind(f64::from(seconds))
        .fetch_one(work.connection())
        .await?;
        let count = u32::try_from(count).map_err(|_| StoreError::Unknown(count.to_string()))?;
        Ok((work, count))
    }

    async fn count_about(
        &self,
        project: &ProjectId,
        kind: EntryKind,
        person: Vouched<'_>,
        seconds: u32,
    ) -> Result<u32, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM record_entry
             WHERE kind = $1 AND issuer = $2 AND subject = $3
               AND recorded_at > now() - make_interval(secs => $4)",
        )
        .bind(kind.as_str())
        .bind(person.issuer)
        .bind(person.subject)
        .bind(f64::from(seconds))
        .fetch_one(&mut *transaction)
        .await?;
        u32::try_from(count).map_err(|_| StoreError::Unknown(count.to_string()))
    }

    /// Only calls recorded before the revocation's own entry count: a call is appended while its
    /// work holds the connector's calls and the revocation's entry while its work holds them
    /// alone, so the entries' ids order them exactly. A revocation without its entry counts every
    /// call. A call has its outcome once an entry answers its run's call of its sequence or marks
    /// it uncertain, or marks any call of its run uncertain, as entries did before calls named a
    /// sequence.
    async fn calls(
        &self,
        project: &ProjectId,
        (connector, revocation): (&str, &RevocationId),
        seconds: u32,
    ) -> Result<Vec<RecordedCall>, StoreError> {
        let mut transaction = in_project(&self.pool, project).await?;
        let rows: Vec<CallRow> = sqlx::query_as(
            "SELECT c.id, c.run_id::text, c.connector, c.method, c.path,
                    c.recorded_at < clock_timestamp() - make_interval(secs => $2),
                    EXISTS (SELECT 1 FROM record_entry u
                            WHERE u.kind IN ('external_call.answered', 'external_call.uncertain')
                              AND u.run_id = c.run_id
                              AND (u.sequence IS NULL OR u.sequence = c.sequence))
             FROM record_entry c
             WHERE c.kind = 'external_call' AND c.connector = $1 AND c.run_id IS NOT NULL
               AND c.id < COALESCE((SELECT min(r.id) FROM record_entry r
                                    WHERE r.revocation_id = $3::uuid
                                      AND r.kind IN ('grant.revoked', 'credential.revoked')),
                                   9223372036854775807)
             ORDER BY c.id",
        )
        .bind(connector)
        .bind(f64::from(seconds))
        .bind(revocation.as_str())
        .fetch_all(&mut *transaction)
        .await?;
        transaction.commit().await?;
        rows.into_iter()
            .map(|(entry, run, connector, method, path, old, ended)| {
                Ok(RecordedCall {
                    entry,
                    run: RunId::parse(&run).map_err(|error| StoreError::Unknown(error.0))?,
                    sent: Sent {
                        connector,
                        method,
                        path,
                    },
                    old,
                    ended,
                })
            })
            .collect()
    }
}
