//! Usage through conductor's own APIs as `conductor serve` serves them, against its migrations in
//! PostgreSQL 18: each tool call, each external call and each attempt of a run metered once with
//! its record entry, for the person who asked, and the operation API's totals of a period, only
//! for the operator who made the project. Each attack the security zones name has its own test,
//! named as the attack.

use serde_json::{Value, json};

use crate::identity::tests::exchange::END_USER;
use crate::identity::tests::governed::{BODY, governed};
use crate::identity::tests::modelled::{CLAUDE, SESSION, answered, call, modelled};
use crate::identity::tests::{Answer, Call, Platformed, project};
use crate::ids::PersonId;
use crate::record::testing::FakeTurns;

const OPERATION: &str = "external/operation.openapi.json";
const WORK: &str = "internal/work.openapi.json";
const RECORD: &str = "internal/record.openapi.json";
const USAGE: &str = "/v1/projects/{project_id}/usage";
/// A period that holds every unit a test meters.
const EVER: &str = "?from=2000-01-01T00:00:00Z&to=2100-01-01T00:00:00Z";
/// An operator nothing creates yet, inserted as the superuser.
const SECOND_OPERATOR: &str = "5d0c7a52-8e1f-4b3a-9c6d-2e7f1a0b3c94";

/// A usage row with the kind of the entry it is metered against: that kind, its meter, its kind,
/// its quantity and its person.
type Metered = (String, String, String, i64, Option<String>);

/// A quantity of a meter's kind for one person.
type PerPerson = (String, String, Option<String>, i64);

impl Platformed {
    /// The usage of `project` the operation API answers to `operator` for the period `query`
    /// names.
    async fn usage_of(&self, operator: Option<&str>, project: &str, query: &str) -> Answer {
        let call = Call {
            query,
            bearer: operator.map(str::to_owned),
            ..Call::new("GET", USAGE, &[project])
        };
        self.send_to(&self.router, OPERATION, call).await
    }

    /// Every usage row, with the kind of its entry, in the order it was metered.
    async fn metered(&self) -> Vec<Metered> {
        sqlx::query_as(
            "SELECT e.kind, u.meter, u.kind, u.quantity, u.person_id::text
             FROM usage u JOIN record_entry e ON e.project_id = u.project_id AND e.id = u.entry_id
             ORDER BY u.entry_id, u.meter, u.kind",
        )
        .fetch_all(&self.database.admin)
        .await
        .unwrap()
    }

    /// Each entry of `run`'s start and of how each of its attempts ended, as its kind and outcome,
    /// in order.
    async fn attempts(&self, run: &str) -> Vec<(String, Option<String>, Option<String>)> {
        sqlx::query_as(
            "SELECT kind, outcome, asked_by::text FROM record_entry
             WHERE run_id = $1::uuid AND kind LIKE 'run.%' ORDER BY id",
        )
        .bind(run)
        .fetch_all(&self.database.admin)
        .await
        .unwrap()
    }

    /// Has `sandbox` take `run` again, once its write was approved, and ask to send that write:
    /// the request it was issued.
    async fn may_send(&self, run: &str) -> Value {
        let work = self.hand_out().await.unwrap();
        assert_eq!(work["run_id"], run);
        let decided = self.ask_call(run, 1, "notes.create").await.json();
        assert_eq!(decided["decision"], "send", "{decided}");
        decided["request"].clone()
    }

    /// Has `egress` record `run`'s call `request` and its answer.
    async fn recorded_and_answered(&self, run: &str, request: &Value) {
        let recorded = self.record_request(run, request).await;
        assert_eq!(recorded.status, 201);
        let answer = json!({"answered": {"status": 201, "body": "{\"id\":1}"}});
        let entry = recorded.json()["entry_id"].clone();
        assert_eq!(self.report(&entry, &answer).await.status, 201);
    }

    /// Has `sandbox` take `run` again, once its write was approved, and send that write, which is
    /// recorded and answered: the request it was issued.
    async fn sends_its_write(&self, run: &str) -> Value {
        let request = self.may_send(run).await;
        self.recorded_and_answered(run, &request).await;
        request
    }

    /// A project of `SECOND_OPERATOR`, made once its credential exists.
    async fn second_operators_project(&self) -> String {
        sqlx::query(
            "INSERT INTO operator_credential (secret_hash) VALUES (sha256(convert_to($1, 'UTF8')))",
        )
        .bind(SECOND_OPERATOR)
        .execute(&self.database.admin)
        .await
        .unwrap();
        project(&self.router, SECOND_OPERATOR, "acme-other").await.0
    }

    /// `egress`'s record of the running `run`'s call `request` and `sandbox`'s report of its
    /// attempt's end, each sent as the project `other`'s: each refused.
    async fn misdirected(&self, other: &str, run: &str, request: &Value) {
        let mut theirs = self.claims_of(request);
        theirs["project_id"] = json!(other);
        let record = Call::new("POST", "/internal/v1/records", &[])
            .json(&json!({"request": self.signed(&theirs), "body": BODY}));
        let recorded = self.send_to(&self.internal, RECORD, record).await;
        assert_eq!(recorded.status, 409);
        let ended = json!({"outcome": "succeeded", "output": "", "startup_micros": 1,
                           "run_micros": 9000});
        let path = "/internal/v1/projects/{project_id}/runs/{run_id}/result";
        let elsewhere = Call::new("POST", path, &[other, run]).json(&ended);
        let reported = self.send_to(&self.internal, WORK, elsewhere).await;
        assert_eq!(reported.status, 409);
    }

    /// Each credential but the operator's, and each project but its own, is refused the usage of
    /// the operator's project, which answers nothing of it to the second operator's.
    async fn refuses_others_usage(&self, other: &str) {
        let (own, operator) = (self.project.as_str(), self.operator.as_str());
        let refused = [
            (Some(SECOND_OPERATOR), own, 404),
            (Some(operator), other, 404),
            (Some(operator), "not-a-project", 404),
            (Some("not-a-credential"), own, 401),
            (None, own, 401),
        ];
        for (credential, project, status) in refused {
            let answer = self.usage_of(credential, project, EVER).await;
            assert_eq!(answer.status, status, "{credential:?} on {project}");
        }
        let none = self.usage_of(Some(SECOND_OPERATOR), other, EVER).await;
        assert_eq!(none.status, 200);
        assert_eq!(none.json()["totals"], json!([]));
    }

    /// The project's usage as the record explains it, per meter, kind and person: only the rows
    /// metered against an entry of the kind their meter counts, for the person that entry's run
    /// or model call acts for, in the order the operation API answers them.
    async fn explained(&self) -> Vec<PerPerson> {
        sqlx::query_as(
            "SELECT u.meter, u.kind, u.person_id::text, sum(u.quantity)::bigint
             FROM usage u
             JOIN record_entry e ON e.project_id = u.project_id AND e.id = u.entry_id
             LEFT JOIN run r ON r.project_id = e.project_id AND r.id = e.run_id
             LEFT JOIN record_entry m ON m.project_id = e.project_id AND m.kind = 'model_call'
                                     AND m.session_id = e.session_id
                                     AND m.session_step = e.session_step
             WHERE u.project_id = $1::uuid
               AND u.person_id IS NOT DISTINCT FROM COALESCE(r.person_id, m.person_id)
               AND ((u.meter = 'model_tokens' AND e.kind = 'model_call.answered')
                    OR (u.kind = 'tool_call' AND e.kind = 'run.started')
                    OR (u.kind = 'external_call' AND e.kind = 'external_call')
                    OR (u.meter = 'compute' AND e.kind IN ('run.waiting', 'run.finished')))
             GROUP BY u.meter, u.kind, u.person_id
             ORDER BY u.meter, u.kind, u.person_id NULLS LAST",
        )
        .bind(&self.project)
        .fetch_all(&self.database.admin)
        .await
        .unwrap()
    }

    /// Two answered model calls of `SESSION`: the first before it named its person, the second
    /// once `turns` says it belongs to `END_USER`: that person's id.
    async fn answered_for_two(&self, turns: &FakeTurns) -> String {
        let project = self.project.clone();
        let before = self.recorded_model_call().await;
        let unknown = json!({"input_tokens": 300, "output_tokens": 40});
        let first = self.outcome(before, &answered(&project, &unknown)).await;
        assert_eq!(first.status, 201);
        self.end_user(END_USER).await;
        let person = self.person_id(END_USER).await;
        turns.belongs_to(SESSION, &PersonId::parse(&person).unwrap());
        turns.under_way(SESSION, "t1/a2/1", "assistant");
        let recorded = self
            .model_call(&call(&project, "t1/a2/1", "assistant", CLAUDE))
            .await;
        let entry = recorded.json()["entry_id"].as_i64().unwrap();
        let known = json!({"input_tokens": 1530, "output_tokens": 120, "cached_input_tokens": 900});
        let second = self.outcome(entry, &answered(&project, &known)).await;
        assert_eq!(second.status, 201);
        person
    }

    /// A run of `add_note` whose write waited, was approved, was sent once and answered, and whose
    /// tool then returned: the run.
    pub async fn ran_to_its_end(&self) -> String {
        let (run, approval) = self.waiting_run().await;
        assert_eq!(self.approve_run(&approval).await.status, 200);
        self.sends_its_write(&run).await;
        assert_eq!(self.finish(&run, "succeeded").await.status, 204);
        run
    }
}

/// The quantities a usage answer gives, per meter, kind and person, each total checked to be the
/// sum of its people.
fn per_person(usage: &Value) -> Vec<PerPerson> {
    let mut quantities = Vec::new();
    for total in usage["totals"].as_array().unwrap() {
        let (meter, kind) = (
            total["meter"].as_str().unwrap(),
            total["kind"].as_str().unwrap(),
        );
        let people = total["people"].as_array().unwrap();
        let summed: i64 = people
            .iter()
            .map(|each| each["quantity"].as_i64().unwrap())
            .sum();
        assert_eq!(total["quantity"].as_i64().unwrap(), summed, "{total}");
        quantities.extend(people.iter().map(|each| {
            let person = each["person_id"].as_str().map(str::to_owned);
            let quantity = each["quantity"].as_i64().unwrap();
            (meter.to_owned(), kind.to_owned(), person, quantity)
        }));
    }
    quantities
}

/// Metering attack 1, for executions and compute: a tool call counts once though its run is handed
/// out again after it waited, an external call once though `egress` asks to record it again, and
/// each attempt once though `sandbox` reports its end again; each unit is one row of its entry,
/// meter and kind, for the person who asked.
#[tokio::test]
async fn a_tool_call_its_external_call_and_each_attempt_count_once_after_a_replay_or_a_retry_in_postgres()
 {
    let (platform, _) = governed().await;
    let (run, approval) = platform.waiting_run().await;
    assert_eq!(platform.finish(&run, "waiting").await.status, 409);
    assert!(platform.hand_out().await.is_none());
    assert_eq!(platform.approve_run(&approval).await.status, 200);
    let request = platform.sends_its_write(&run).await;
    assert!(platform.hand_out().await.is_none());
    assert_eq!(platform.record_request(&run, &request).await.status, 409);
    assert_eq!(platform.finish(&run, "succeeded").await.status, 204);
    for again in ["succeeded", "failed", "waiting"] {
        assert_eq!(platform.finish(&run, again).await.status, 409, "{again}");
    }
    let person = Some(platform.person_id(END_USER).await);
    let row = |entry: &str, meter: &str, kind: &str, quantity: i64| {
        let named = (entry.to_owned(), meter.to_owned(), kind.to_owned());
        (named.0, named.1, named.2, quantity, person.clone())
    };
    // Each attempt reported 2400 microseconds, 3 milliseconds rounded up.
    assert_eq!(
        platform.metered().await,
        [
            row("run.started", "executions", "tool_call", 1),
            row("run.waiting", "compute", "milliseconds", 3),
            row("external_call", "executions", "external_call", 1),
            row("run.finished", "compute", "milliseconds", 3),
        ]
    );
    let started: i64 = sqlx::query_scalar("SELECT id FROM record_entry WHERE kind = 'run.started'")
        .fetch_one(&platform.database.admin)
        .await
        .unwrap();
    let twice = sqlx::query(
        "INSERT INTO usage (project_id, entry_id, meter, kind, quantity)
         VALUES ($1::uuid, $2, 'executions', 'tool_call', 1)",
    )
    .bind(&platform.project)
    .bind(started)
    .execute(&platform.database.admin)
    .await;
    assert!(twice.is_err(), "a second row of an entry's meter and kind");
}

/// Action record attack 5, for a run's attempts: each attempt leaves exactly one entry of how it
/// ended, metered with its compute, and the run one of its first start, each naming the person who
/// asked, even after a replay, when an attempt's end is reported again, and when the approval came
/// before the attempt reported that it waits.
#[tokio::test]
async fn each_attempt_of_a_run_leaves_exactly_one_entry_even_after_a_replay_in_postgres() {
    let (platform, _) = governed().await;
    let (run, approval) = platform.waiting_run().await;
    let asked = Some(platform.person_id(END_USER).await);
    let entry = |kind: &str, outcome: Option<&str>| {
        (kind.to_owned(), outcome.map(str::to_owned), asked.clone())
    };
    assert_eq!(platform.finish(&run, "waiting").await.status, 409);
    assert_eq!(platform.approve_run(&approval).await.status, 200);
    platform.sends_its_write(&run).await;
    assert_eq!(platform.finish(&run, "succeeded").await.status, 204);
    assert_eq!(platform.finish(&run, "succeeded").await.status, 409);
    assert_eq!(
        platform.attempts(&run).await,
        [
            entry("run.started", None),
            entry("run.waiting", None),
            entry("run.finished", Some("succeeded"))
        ]
    );

    let early = platform.tool_call("add_note").await.json()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(platform.hand_out().await.unwrap()["run_id"], early.as_str());
    let decided = platform.ask_call(&early, 1, "notes.create").await.json();
    assert_eq!(decided, json!({"decision": "wait"}));
    let approval: String =
        sqlx::query_scalar("SELECT approval_id::text FROM step WHERE run_id = $1::uuid")
            .bind(&early)
            .fetch_one(&platform.database.admin)
            .await
            .unwrap();
    assert_eq!(platform.approve_run(&approval).await.status, 200);
    assert_eq!(platform.finish(&early, "waiting").await.status, 204);
    assert_eq!(platform.finish(&early, "waiting").await.status, 409);
    platform.sends_its_write(&early).await;
    assert_eq!(platform.finish(&early, "failed").await.status, 204);
    assert_eq!(
        platform.attempts(&early).await,
        [
            entry("run.started", None),
            entry("run.waiting", None),
            entry("run.finished", Some("failed"))
        ]
    );
    let unmetered: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM record_entry e
         WHERE e.kind IN ('run.waiting', 'run.finished')
           AND (SELECT count(*) FROM usage u
                WHERE u.entry_id = e.id AND u.meter = 'compute') <> 1",
    )
    .fetch_one(&platform.database.admin)
    .await
    .unwrap();
    assert_eq!(unmetered, 0, "an attempt without exactly one compute row");
}

/// Metering attack 5: usage is counted for the project whose run it was, a run's end or call sent
/// as another project's counts nothing, and the operation API answers a project's usage only to
/// the operator who made it.
#[tokio::test]
async fn usage_is_counted_for_the_project_whose_call_it_was_and_answered_only_to_its_operator_in_postgres()
 {
    let (platform, _) = governed().await;
    let other = platform.second_operators_project().await;
    let (run, approval) = platform.waiting_run().await;
    assert_eq!(platform.approve_run(&approval).await.status, 200);
    let request = platform.may_send(&run).await;
    platform.misdirected(&other, &run, &request).await;
    platform.recorded_and_answered(&run, &request).await;
    assert_eq!(platform.finish(&run, "succeeded").await.status, 204);
    let projects: Vec<String> = sqlx::query_scalar("SELECT DISTINCT project_id::text FROM usage")
        .fetch_all(&platform.database.admin)
        .await
        .unwrap();
    assert_eq!(projects, std::slice::from_ref(&platform.project));
    let operator = platform.operator.clone();
    let own = platform
        .usage_of(Some(&operator), &platform.project, EVER)
        .await;
    assert_eq!(own.status, 200);
    let person = Some(platform.person_id(END_USER).await);
    let quantity = |meter: &str, kind: &str, quantity: i64| {
        (meter.to_owned(), kind.to_owned(), person.clone(), quantity)
    };
    assert_eq!(
        per_person(&own.json()),
        [
            quantity("compute", "milliseconds", 6),
            quantity("executions", "external_call", 1),
            quantity("executions", "tool_call", 1),
        ]
    );
    platform.refuses_others_usage(&other).await;
}

/// Metering attack 6, over model tokens, executions and compute: the totals the operation API
/// answers for a period are the record's, with no difference, per meter and kind and per person
/// who asked: each row belongs to one entry of the kind its meter counts, for the person that
/// entry's run or session acts for, and none is left out.
#[tokio::test]
async fn the_usage_the_operation_api_answers_matches_the_record_with_no_difference_in_postgres() {
    let (platform, session, turns) = modelled().await;
    assert_eq!(platform.enter(&session, "notes").await.status, 200);
    let person = platform.answered_for_two(&turns).await;
    platform.ran_to_its_end().await;
    let operator = platform.operator.clone();
    let answer = platform
        .usage_of(Some(&operator), &platform.project, EVER)
        .await;
    assert_eq!(answer.status, 200);
    let explained = platform.explained().await;
    assert_eq!(per_person(&answer.json()), explained);
    let explained_in_all: i64 = explained.iter().map(|(_, _, _, each)| each).sum();
    let metered_in_all: i64 = platform.metered().await.iter().map(|row| row.3).sum();
    assert_eq!(
        explained_in_all, metered_in_all,
        "a row the record does not explain"
    );
    let unmetered: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM record_entry e
         WHERE e.kind IN ('run.started', 'external_call', 'run.waiting', 'run.finished')
           AND (SELECT count(*) FROM usage u WHERE u.entry_id = e.id) <> 1",
    )
    .fetch_one(&platform.database.admin)
    .await
    .unwrap();
    assert_eq!(unmetered, 0, "an entry metered other than once");
    for (meter, kind, person, quantity) in [
        ("model_tokens", "input", Some(person.as_str()), 1530),
        ("model_tokens", "input", None, 300),
        ("compute", "milliseconds", Some(person.as_str()), 6),
        ("executions", "tool_call", Some(person.as_str()), 1),
    ] {
        let row = (
            meter.to_owned(),
            kind.to_owned(),
            person.map(str::to_owned),
            quantity,
        );
        assert!(explained.contains(&row), "{row:?}");
    }
}

/// A period holds the usage metered from its first moment up to its end, and one that is not a
/// period of RFC 3339 moments, `from` first, is refused.
#[tokio::test]
async fn a_period_holds_only_the_usage_metered_in_it_in_postgres() {
    let (platform, _) = governed().await;
    platform.ran_to_its_end().await;
    sqlx::query(
        "UPDATE usage SET recorded_at = '2001-06-01T12:00:00Z'
         WHERE meter = 'executions' AND kind = 'tool_call'",
    )
    .execute(&platform.database.admin)
    .await
    .unwrap();
    let (project, operator) = (platform.project.clone(), platform.operator.clone());
    let kinds = |query: &'static str| {
        let platform = &platform;
        let (project, operator) = (project.clone(), operator.clone());
        async move {
            let answer = platform.usage_of(Some(&operator), &project, query).await;
            assert_eq!(answer.status, 200, "{query}");
            let totals = answer.json()["totals"].as_array().unwrap().clone();
            let kinds: Vec<String> = totals
                .iter()
                .map(|total| total["kind"].as_str().unwrap().to_owned())
                .collect();
            kinds
        }
    };
    assert_eq!(
        kinds("?from=2001-06-01T12:00:00Z&to=2001-06-01T12:00:00.000001Z").await,
        ["tool_call"]
    );
    assert_eq!(
        kinds("?from=2001-06-01T09:00:01-03:00&to=2002-01-01T00:00:00Z").await,
        Vec::<String>::new(),
        "09:00:01 at -03:00 is after the moment it was metered"
    );
    assert_eq!(
        kinds(EVER).await,
        ["milliseconds", "external_call", "tool_call"]
    );
    for query in [
        "",
        "?from=2000-01-01T00:00:00Z",
        "?to=2100-01-01T00:00:00Z",
        "?from=2100-01-01T00:00:00Z&to=2000-01-01T00:00:00Z",
        "?from=2000-01-01T00:00:00Z&to=2000-01-01T00:00:00Z",
        "?from=2000-01-01&to=2100-01-01",
        "?from=yesterday&to=now",
    ] {
        let answer = platform.usage_of(Some(&operator), &project, query).await;
        assert_eq!(answer.status, 400, "{query}");
    }
}

impl Platformed {
    /// Has the database refuse every usage row while `refusing` holds, as a meter that cannot be
    /// written would.
    async fn usage_fails(&self, refusing: bool) {
        let statement = if refusing {
            "CREATE FUNCTION usage_fails() RETURNS trigger LANGUAGE plpgsql AS
                 $$ BEGIN RAISE EXCEPTION 'the usage cannot be written'; END $$;
             CREATE TRIGGER usage_fails BEFORE INSERT ON usage FOR EACH ROW
                 EXECUTE FUNCTION usage_fails();"
        } else {
            "DROP TRIGGER usage_fails ON usage; DROP FUNCTION usage_fails();"
        };
        sqlx::raw_sql(statement)
            .execute(&self.database.admin)
            .await
            .unwrap();
    }

    /// Checks that the internal APIs answer `POST path` with `body` with an internal error while
    /// usage fails, read without the contract, which declares no store's failure.
    async fn fails_while_usage_does(&self, path: &str, body: &Value) {
        self.usage_fails(true).await;
        let request = axum::http::Request::post(path)
            .header("content-type", "application/json")
            .body(axum::body::Body::from(body.to_string()))
            .unwrap();
        let answer = tower::ServiceExt::oneshot(self.internal.clone(), request)
            .await
            .unwrap();
        assert_eq!(answer.status().as_u16(), 500, "{path}");
        self.usage_fails(false).await;
    }

    /// How many entries of `kind` the record keeps, and how many of them are metered.
    async fn metering(&self, kind: &str) -> (i64, i64) {
        sqlx::query_as(
            "SELECT count(*), count(*) FILTER (WHERE EXISTS (
                 SELECT 1 FROM usage u WHERE u.project_id = e.project_id AND u.entry_id = e.id))
             FROM record_entry e WHERE e.kind = $1",
        )
        .bind(kind)
        .fetch_one(&self.database.admin)
        .await
        .unwrap()
    }

    /// Has `run`'s start, its attempt's end at its wait, and its call's record each fail once while
    /// usage does, and then be kept, with its write approved in between.
    async fn metered_once_usage_is_written(&self, run: &str) {
        let project = self.project.clone();
        let work = format!("/internal/v1/projects/{project}/work");
        self.fails_while_usage_does(&work, &json!({})).await;
        assert_eq!(self.metering("run.started").await, (0, 0));
        let approval = self.until_it_waits_failing_once(run).await;
        assert_eq!(self.approve_run(&approval).await.status, 200);
        let request = self.may_send(run).await;
        let body = json!({"request": request, "body": BODY});
        self.fails_while_usage_does("/internal/v1/records", &body)
            .await;
        assert_eq!(self.metering("external_call").await, (0, 0));
        self.recorded_and_answered(run, &request).await;
    }

    /// Has `sandbox` take `run`, ask for its write, which waits, and report its attempt's end at
    /// it, which fails once while usage does: the approval the write waits for.
    async fn until_it_waits_failing_once(&self, run: &str) -> String {
        assert_eq!(self.hand_out().await.unwrap()["run_id"], run);
        let decided = self.ask_call(run, 1, "notes.create").await;
        assert_eq!(decided.json(), json!({"decision": "wait"}));
        let result = format!("/internal/v1/projects/{}/runs/{run}/result", self.project);
        let ended = json!({"outcome": "waiting", "output": "", "startup_micros": 1,
                           "run_micros": 2400});
        self.fails_while_usage_does(&result, &ended).await;
        assert_eq!(self.metering("run.waiting").await, (0, 0));
        assert_eq!(self.finish(run, "waiting").await.status, 204);
        self.read_tool_call(run).await["approval_id"]
            .as_str()
            .unwrap()
            .to_owned()
    }
}

/// While the database refuses every usage row, no entry that meters is kept, since each meter
/// writes its usage in the transaction of the entry it names; once it takes them again, each such
/// entry is kept with its usage.
#[tokio::test]
async fn every_usage_row_is_written_in_the_transaction_of_its_entry_in_postgres() {
    let (platform, session, _) = modelled().await;
    assert_eq!(platform.enter(&session, "notes").await.status, 200);
    let accepted = platform.tool_call("add_note").await.json();
    let run = accepted["id"].as_str().unwrap().to_owned();
    platform.metered_once_usage_is_written(&run).await;
    let entry = platform.recorded_model_call().await;
    let usage = json!({"input_tokens": 120, "output_tokens": 30});
    let answer = answered(&platform.project, &usage);
    let outcome = format!("/internal/v1/records/{entry}/outcome");
    platform.fails_while_usage_does(&outcome, &answer).await;
    assert_eq!(platform.metering("model_call.answered").await, (0, 0));
    assert_eq!(platform.outcome(entry, &answer).await.status, 201);
    for kind in [
        "run.started",
        "run.waiting",
        "external_call",
        "model_call.answered",
    ] {
        assert_eq!(platform.metering(kind).await, (1, 1), "{kind}");
    }
}
