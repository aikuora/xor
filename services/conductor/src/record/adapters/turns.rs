//! Sessions' turns a test sets: the model step under way in each session, and each session queued
//! again; and entries a test appends as the superuser.

use std::collections::HashMap;
use std::future::ready;
use std::sync::Mutex;

use crate::database::Work;
use crate::database::testing::Database;
use crate::ids::{AgentSessionId, PersonId, ProjectId};

use super::super::domain::SessionStep;
use super::super::ports::{Pending, Turns};

#[derive(Default)]
pub struct FakeTurns {
    steps: Mutex<HashMap<String, (String, String)>>,
    people: Mutex<HashMap<String, PersonId>>,
    requeued: Mutex<Vec<String>>,
}

impl FakeTurns {
    /// `session`'s running turn has the model step `step` of `agent` under way.
    pub fn under_way(&self, session: &str, step: &str, agent: &str) {
        let under_way = (step.to_owned(), agent.to_owned());
        self.steps
            .lock()
            .unwrap()
            .insert(session.to_owned(), under_way);
    }

    /// `session` belongs to `person`.
    pub fn belongs_to(&self, session: &str, person: &PersonId) {
        self.people
            .lock()
            .unwrap()
            .insert(session.to_owned(), person.clone());
    }

    /// Each session queued again, in order.
    pub fn requeued(&self) -> Vec<String> {
        self.requeued.lock().unwrap().clone()
    }
}

impl Turns for FakeTurns {
    fn current_model_step<'a>(
        &'a self,
        _work: &'a mut Work,
        _project: &'a ProjectId,
        session: &'a AgentSessionId,
    ) -> Pending<'a, Option<(SessionStep, String)>> {
        let steps = self.steps.lock().unwrap();
        let current = steps
            .get(session.as_str())
            .and_then(|(step, agent)| SessionStep::model(step).map(|step| (step, agent.clone())));
        Box::pin(ready(Ok(current)))
    }

    fn person<'a>(
        &'a self,
        _work: &'a mut Work,
        _project: &'a ProjectId,
        session: &'a AgentSessionId,
    ) -> Pending<'a, Option<PersonId>> {
        let person = self.people.lock().unwrap().get(session.as_str()).cloned();
        Box::pin(ready(Ok(person)))
    }

    fn hold<'a>(
        &'a self,
        _work: &'a mut Work,
        _project: &'a ProjectId,
        _session: &'a AgentSessionId,
    ) -> Pending<'a, ()> {
        Box::pin(ready(Ok(())))
    }

    fn requeue<'a>(
        &'a self,
        _work: &'a mut Work,
        _project: &'a ProjectId,
        session: &'a AgentSessionId,
    ) -> Pending<'a, ()> {
        self.requeued.lock().unwrap().push(session.to_string());
        Box::pin(ready(Ok(())))
    }
}

/// Appends, as the superuser, an entry of the project `binds[0]` with `columns` set to `values`,
/// SQL over the text `binds` as `$1`, `$2` and on, taking its `seq` from the project's head as
/// every append does: the entry's id.
pub async fn appended(database: &Database, (columns, values): (&str, &str), binds: &[&str]) -> i64 {
    let statement = format!(
        "WITH head AS (
             INSERT INTO chain_head (project_id, seq) VALUES ($1::uuid, 1)
             ON CONFLICT (project_id) DO UPDATE SET seq = chain_head.seq + 1 RETURNING seq)
         INSERT INTO record_entry (project_id, seq, {columns})
         SELECT $1::uuid, head.seq, {values} FROM head RETURNING id"
    );
    let mut query = sqlx::query_scalar(sqlx::AssertSqlSafe(statement));
    for bind in binds {
        query = query.bind(*bind);
    }
    query.fetch_one(&database.admin).await.unwrap()
}
