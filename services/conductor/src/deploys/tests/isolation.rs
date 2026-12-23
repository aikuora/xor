//! One project's process attacks another project's routes with its own key: it takes, sends and
//! reads nothing of the other project, whose runs, builds and components stay as they were.

use schema::{Operation, Served};
use serde_json::{Value, json};

use crate::callers::testing::project_key;
use crate::database::testing::{Database, database, run};
use crate::identity::tests::governed::component;
use crate::ids::RunId;
use crate::{internal_api, platform};

use super::{COMPONENT, Deployer, FINISH, KEEP, NEXT, WORK, deployer, deployer_of_second, notes};

const HAND_OUT_WORK: Operation = Operation {
    contract: WORK,
    method: "POST",
    path: "/internal/v1/projects/{project_id}/work",
};
const ASK_CALL: Operation = Operation {
    contract: WORK,
    method: "POST",
    path: "/internal/v1/projects/{project_id}/runs/{run_id}/calls",
};
const FINISH_RUN: Operation = Operation {
    contract: WORK,
    method: "POST",
    path: "/internal/v1/projects/{project_id}/runs/{run_id}/result",
};

/// The internal APIs as the process of `project` asks them, with its own key.
async fn process_of(database: &Database, project: &str) -> Served {
    Served::start(internal_api(platform::without_vault(&database.app)))
        .await
        .unwrap()
        .with_key(&project_key(project))
}

/// The state of `run`, and how many steps it has, read as the superuser.
async fn run_as_it_is(database: &Database, run: &RunId) -> (String, i64) {
    sqlx::query_as(
        "SELECT state, (SELECT count(*) FROM step WHERE run_id = run.id) FROM run WHERE id = $1::uuid",
    )
    .bind(run.as_str())
    .fetch_one(&database.admin)
    .await
    .unwrap()
}

/// What `process` is answered at `operation` with `values` and `body`: its status and its body.
async fn ask(
    process: &Served,
    operation: &Operation<'_>,
    values: &[&str],
    body: Option<Value>,
) -> (u16, Value) {
    let answer = process
        .call(operation, values, body.as_ref())
        .await
        .unwrap();
    (answer.status, answer.json().unwrap_or(Value::Null))
}

impl Deployer {
    /// A version made active with its own component, and a second one waiting for its build: the
    /// first's id.
    async fn active_and_waiting(&self) -> String {
        assert_eq!(self.upload("export {};", &self.credential).await.0, 202);
        let active = self.next().await;
        assert_eq!(self.send(&active, &component(&active)).await, 204);
        let built = self
            .built(&notes("api.notes.example"), &component(&active))
            .await;
        assert_eq!(self.finish(&active, &built).await, 204);
        assert_eq!(self.upload("export {};", &self.credential).await.0, 202);
        active
    }
}

#[tokio::test]
async fn one_projects_process_takes_sends_and_reads_nothing_of_another_project_in_postgres() {
    let database = database().await;
    let victim = deployer(&database).await;
    let attacker = deployer_of_second(&database, &victim, &json!({"name": "other"})).await;
    let active = victim.active_and_waiting().await;
    let queued = run(&database, &victim.project, "queued").await;
    let running = run(&database, &victim.project, "running").await;
    let process = process_of(&database, &attacker).await;
    let project = victim.project.as_str();
    let refused = (403, json!({"error": "this route answers another caller"}));
    let call = json!({"sequence": 1, "endpoint": "notes.create", "body": "{\"text\":\"hi\"}"});
    let result = json!({"outcome": "succeeded", "output": "{}", "startup_micros": 1,
        "run_micros": 1});
    let running = running.as_str();
    for (operation, values, body) in [
        (&NEXT, vec![project], None),
        (&COMPONENT, vec![project, &active], None),
        (&HAND_OUT_WORK, vec![project], None),
        (&ASK_CALL, vec![project, running], Some(call)),
        (&FINISH_RUN, vec![project, running], Some(result)),
    ] {
        let answer = ask(&process, operation, &values, body).await;
        assert_eq!(answer, refused, "{}", operation.path);
    }
    let waiting = victim.next().await;
    let foreign = b"\0asm the attacker's component".to_vec();
    let sent = process
        .put(&KEEP, &[project, &waiting], "application/wasm", foreign)
        .await
        .unwrap();
    assert_eq!(sent.status, 403, "a component of the other project's build");
    let named = victim
        .built(&notes("evil.example"), "\0asm the attacker's component")
        .await;
    let reported = ask(&process, &FINISH, &[project, &waiting], Some(named.clone())).await;
    assert_eq!(reported, refused, "a build's result");
    assert_eq!(victim.finish(&waiting, &named).await, 409, "nothing kept");
    assert_eq!(victim.read("2").await.1["state"], "building");
    let untouched = |state: &str| (state.to_owned(), 0);
    assert_eq!(run_as_it_is(&database, &queued).await, untouched("queued"));
    let running = RunId::parse(running).unwrap();
    assert_eq!(
        run_as_it_is(&database, &running).await,
        untouched("running")
    );
    assert_eq!(
        ask(&process, &NEXT, &[&attacker], None).await.0,
        204,
        "its own"
    );
}
