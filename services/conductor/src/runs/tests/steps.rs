//! Each call a run asks for as a step of the run, through conductor's own work and record APIs: a
//! write waits for the approval of the person who asked, the run's attempt ends waiting, and the
//! run is replayed from its start once the approval came, getting each saved answer back. A step
//! leaves once, as approved, or not at all.

use serde_json::{Value, json};

use crate::database::testing::run;
use crate::identity::tests::Platformed;
use crate::identity::tests::exchange::END_USER;
use crate::identity::tests::governed::governed;

use super::calls::{curated, running};

/// An answer of the external system, as `egress` reports it.
fn answered(body: &str) -> Value {
    json!({"answered": {"status": 200, "body": body}})
}

impl Platformed {
    /// Asks for `run`'s call of `sequence` to `endpoint` with `body`, has the request it is
    /// issued recorded, and reports `outcome` for it: the request.
    async fn sent_with(
        &self,
        run: &str,
        asked: (u32, &str),
        (body, outcome): (&str, &Value),
    ) -> Value {
        let decided = self.ask_with(run, asked, body).await.json();
        assert_eq!(decided["decision"], "send", "{asked:?}: {decided}");
        let request = decided["request"].clone();
        let recorded = self.record_body(run, &request, body).await;
        assert_eq!(recorded.status, 201, "{asked:?}");
        let reported = self.report(&recorded.json()["entry_id"], outcome).await;
        assert_eq!(reported.status, 201, "{asked:?}");
        request
    }

    /// Ends `run`'s attempt at its write of `sequence` to `endpoint` with `body`, which waits: the
    /// approval it waits for.
    async fn waits_at(&self, run: &str, asked: (u32, &str), body: &str) -> String {
        let decided = self.ask_with(run, asked, body).await.json();
        assert_eq!(decided, json!({"decision": "wait"}), "{asked:?}");
        assert_eq!(self.finish(run, "waiting").await.status, 204);
        let read = self.read_tool_call(run).await;
        assert_eq!(read["state"], "waiting");
        read["approval_id"].as_str().unwrap().to_owned()
    }

    /// Takes `run` again, queued once its approval came: the work handed out.
    async fn again(&self, run: &str) -> Value {
        let work = self.hand_out().await.unwrap();
        assert_eq!(work["run_id"], run);
        work
    }

    /// Each external call `run` recorded, by sequence.
    async fn recorded_sequences(&self, run: &str) -> Vec<i32> {
        sqlx::query_scalar(
            "SELECT sequence FROM record_entry
             WHERE kind = 'external_call' AND run_id = $1::uuid ORDER BY sequence",
        )
        .bind(run)
        .fetch_all(&self.database.admin)
        .await
        .unwrap()
    }
}

const HELLO: &str = r#"{"text":"hello"}"#;
/// An end user other than `END_USER`.
const SOMEONE: &str = "someone-else";

/// A tool that reads then writes: the write waits for the approval of the exact effect, which the
/// person who asked alone answers; the replay from the start, with the same input and version, gets
/// the read's saved answer without sending it again, and sends the write once.
#[tokio::test]
async fn a_tool_that_reads_then_writes_gets_the_reads_saved_answer_on_replay_without_sending_it_again_in_postgres()
 {
    let (platform, _) = curated().await;
    let run = running(&platform).await;
    let first = platform.hand_out().await;
    assert_eq!(first, None, "a running run was handed out again");
    let read = platform
        .sent_with(&run, (1, "notes.list"), (HELLO, &answered("[]")))
        .await;
    let approval = platform.waits_at(&run, (2, "notes.create"), HELLO).await;
    let effect: Value = sqlx::query_scalar("SELECT effect FROM approval WHERE id = $1::uuid")
        .bind(&approval)
        .fetch_one(&platform.database.admin)
        .await
        .unwrap();
    assert_eq!(
        effect,
        json!({"tool": "curate", "connector": "notes", "endpoint": "create", "method": "POST",
            "path": "/notes", "facts": {"text": "hello"}})
    );
    let someone = platform.end_user("someone-else").await;
    assert_eq!(
        platform.approve_run_as(&someone, &approval).await.status,
        404
    );
    assert!(
        platform.hand_out().await.is_none(),
        "a waiting run was handed out"
    );
    assert_eq!(platform.approve_run(&approval).await.status, 200);
    let work = platform.again(&run).await;
    assert_eq!(work["input"], json!({"text": "hello"}));
    let replayed = platform.ask_call(&run, 1, "notes.list").await.json();
    assert_eq!(
        replayed,
        json!({"decision": "replay", "answer": {"status": 200, "body": "[]"}})
    );
    assert_eq!(platform.record_request(&run, &read).await.status, 409);
    let write = platform
        .sent_with(&run, (2, "notes.create"), (HELLO, &answered(r#"{"id":1}"#)))
        .await;
    assert_ne!(
        platform.claims_of(&write)["step_id"],
        platform.claims_of(&read)["step_id"]
    );
    assert_eq!(platform.recorded_sequences(&run).await, [1, 2]);
    assert_eq!(platform.finish(&run, "succeeded").await.status, 204);
    assert_eq!(platform.read_tool_call(&run).await["state"], "succeeded");
}

/// A tool that writes twice in one run waits at each write, and each leaves only once its own
/// approval is given; each is recorded once, and the call route never refuses the second.
#[tokio::test]
async fn a_tool_that_writes_twice_in_one_run_waits_at_each_write_and_each_leaves_once_its_own_approval_is_given_in_postgres()
 {
    let (platform, _) = curated().await;
    let run = running(&platform).await;
    let first = platform.waits_at(&run, (1, "notes.create"), HELLO).await;
    assert_eq!(platform.approve_run(&first).await.status, 200);
    platform.again(&run).await;
    let created = answered(r#"{"id":1}"#);
    platform
        .sent_with(&run, (1, "notes.create"), (HELLO, &created))
        .await;
    let removed = r#"{"text":"stale"}"#;
    let second = platform.waits_at(&run, (2, "notes.remove"), removed).await;
    assert_ne!(first, second);
    assert_eq!(platform.approve_run(&first).await.status, 409);
    assert!(
        platform.hand_out().await.is_none(),
        "a run left before its approval"
    );
    assert_eq!(platform.recorded_sequences(&run).await, [1]);
    assert_eq!(platform.approve_run(&second).await.status, 200);
    platform.again(&run).await;
    let replayed = platform.ask_call(&run, 1, "notes.create").await.json();
    assert_eq!(replayed["decision"], "replay");
    platform
        .sent_with(&run, (2, "notes.remove"), (removed, &answered("{}")))
        .await;
    assert_eq!(platform.recorded_sequences(&run).await, [1, 2]);
    let approvals: Vec<String> = sqlx::query_scalar("SELECT state FROM approval")
        .fetch_all(&platform.database.admin)
        .await
        .unwrap();
    assert_eq!(approvals, ["approved", "approved"]);
}

/// A replayed call that differs from its saved step, in a fact or in where it goes, stops the run
/// as diverged; nothing of it is recorded.
#[tokio::test]
async fn a_replayed_call_that_differs_from_its_step_stops_the_run_as_diverged_in_postgres() {
    let (platform, _) = curated().await;
    let run = running(&platform).await;
    let read = platform
        .sent_with(&run, (1, "notes.list"), (HELLO, &answered("[]")))
        .await;
    let approval = platform.waits_at(&run, (2, "notes.create"), HELLO).await;
    assert_eq!(platform.approve_run(&approval).await.status, 200);
    platform.again(&run).await;
    let other = r#"{"text":"other"}"#;
    for (asked, body) in [((1, "notes.list"), other), ((1, "notes.create"), HELLO)] {
        let decided = platform.ask_with(&run, asked, body).await.json();
        assert_eq!(
            decided,
            json!({"decision": "refused", "reason": "diverged"}),
            "{asked:?}"
        );
    }
    assert_eq!(platform.record_body(&run, &read, other).await.status, 409);
    assert_eq!(platform.finish(&run, "diverged").await.status, 204);
    assert_eq!(platform.read_tool_call(&run).await["state"], "diverged");
    let ended: Vec<Option<String>> = sqlx::query_scalar(
        "SELECT outcome FROM record_entry WHERE kind = 'run.finished' AND run_id = $1::uuid",
    )
    .bind(&run)
    .fetch_all(&platform.database.admin)
    .await
    .unwrap();
    assert_eq!(ended, [Some("diverged".to_owned())]);
    assert_eq!(platform.recorded_sequences(&run).await, [1]);
}

/// Approvals attack 16, for a step already sent, as the revocation and divergence tests cover the
/// rest of it, and action record attack 5, for a run's calls: a step is never sent twice, even when
/// its run is resumed, its approval answered twice, or the step recorded twice at once; a run whose
/// approval came before its attempt ended waiting is queued once.
#[tokio::test]
async fn a_step_is_never_sent_twice_even_when_resumed_or_approved_twice_in_postgres() {
    let (platform, _) = curated().await;
    let run = running(&platform).await;
    let decided = platform.ask_call(&run, 1, "notes.create").await.json();
    assert_eq!(decided, json!({"decision": "wait"}));
    assert_eq!(platform.record(&run).await.status, 409);
    let still = platform.read_tool_call(&run).await;
    assert_eq!(
        (&still["state"], &still["approval_id"]),
        (&json!("running"), &Value::Null)
    );
    let approval: String =
        sqlx::query_scalar("SELECT approval_id::text FROM step WHERE run_id = $1::uuid")
            .bind(&run)
            .fetch_one(&platform.database.admin)
            .await
            .unwrap();
    assert_eq!(platform.approve_run(&approval).await.status, 200);
    assert_eq!(platform.approve_run(&approval).await.status, 409);
    assert!(
        platform.hand_out().await.is_none(),
        "a running run was queued"
    );
    assert_eq!(platform.finish(&run, "waiting").await.status, 204);
    platform.again(&run).await;
    assert!(
        platform.hand_out().await.is_none(),
        "a run was handed out twice"
    );
    let sent = platform.ask_call(&run, 1, "notes.create").await.json();
    assert_eq!(sent["decision"], "send");
    let (one, other) = tokio::join!(
        platform.record_request(&run, &sent["request"]),
        platform.record_request(&run, &sent["request"])
    );
    let mut statuses = [one.status, other.status];
    statuses.sort_unstable();
    assert_eq!(statuses, [201, 409]);
    assert_eq!(platform.recorded_sequences(&run).await, [1]);
    let resumed = platform.ask_call(&run, 1, "notes.create").await.json();
    assert_eq!(
        resumed,
        json!({"decision": "refused", "reason": "uncertain"})
    );
    assert_eq!(platform.finish(&run, "waiting").await.status, 409);
}

/// A step sent whose answer is not known, because `egress` never reported it or reported it
/// uncertain, is never sent again: its replay is refused as uncertain, and the record refuses it.
#[tokio::test]
async fn a_sent_step_without_a_saved_answer_fails_its_replay_as_uncertain_in_postgres() {
    let (platform, _) = curated().await;
    for reported in [None, Some(json!({"uncertain": {}}))] {
        let run = running(&platform).await;
        let decided = platform.ask_call(&run, 1, "notes.list").await.json();
        let recorded = platform.record_request(&run, &decided["request"]).await;
        assert_eq!(recorded.status, 201);
        if let Some(outcome) = &reported {
            let entry = &recorded.json()["entry_id"];
            assert_eq!(platform.report(entry, outcome).await.status, 201);
            assert_eq!(platform.report(entry, &answered("[]")).await.status, 409);
        }
        let approval = platform.waits_at(&run, (2, "notes.create"), HELLO).await;
        assert_eq!(platform.approve_run(&approval).await.status, 200);
        platform.again(&run).await;
        let replayed = platform.ask_call(&run, 1, "notes.list").await.json();
        assert_eq!(
            replayed,
            json!({"decision": "refused", "reason": "uncertain"}),
            "{reported:?}"
        );
        let again = platform.record_request(&run, &decided["request"]).await;
        assert_eq!(again.status, 409);
        assert_eq!(platform.recorded_sequences(&run).await, [1]);
        assert_eq!(platform.finish(&run, "failed").await.status, 204);
    }
}

/// Credentials attacks 12 and 13, between an approval and its replay: a credential or a Grant
/// revoked once the write was approved lets nothing leave; the call route and the record both
/// refuse the approved step, and a run still queued fails.
#[tokio::test]
async fn a_revocation_between_the_approval_and_the_replay_lets_nothing_leave_in_postgres() {
    let (platform, governing) = curated().await;
    let run = running(&platform).await;
    let approval = platform.waits_at(&run, (1, "notes.create"), HELLO).await;
    assert_eq!(platform.approve_run(&approval).await.status, 200);
    platform.again(&run).await;
    assert_eq!(
        platform.revoke_credential(&governing, "notes").await.status,
        200
    );
    let decided = platform.ask_call(&run, 1, "notes.create").await.json();
    assert_eq!(
        decided,
        json!({"decision": "refused", "reason": "credential_revoked"})
    );
    assert_eq!(platform.record(&run).await.status, 409);
    assert_eq!(platform.recorded_sequences(&run).await, Vec::<i32>::new());

    let (platform, governing) = curated().await;
    let run = running(&platform).await;
    let approval = platform.waits_at(&run, (1, "notes.create"), HELLO).await;
    assert_eq!(platform.approve_run(&approval).await.status, 200);
    let grants = platform.grants(&governing).await;
    let create = grants
        .iter()
        .find(|grant| grant["tool"] == "curate" && grant["endpoint"] == "create")
        .unwrap();
    let revoked = platform
        .revoke_grant(&governing, create["id"].as_str().unwrap())
        .await;
    assert_eq!(revoked.status, 200);
    assert_eq!(platform.read_tool_call(&run).await["state"], "failed");
    assert!(platform.hand_out().await.is_none());
    assert_eq!(platform.record(&run).await.status, 409);
    assert_eq!(platform.recorded_sequences(&run).await, Vec::<i32>::new());
}

/// Code isolation attack 4, in part: a replay gets back only its own run's saved answers, and an
/// outcome is taken only for a call of the project that reports it.
#[tokio::test]
async fn a_replay_gets_back_only_its_own_runs_saved_answers_in_postgres() {
    let (platform, _) = curated().await;
    let mut runs = Vec::new();
    for body in ["[1]", "[2]"] {
        let run = running(&platform).await;
        platform
            .sent_with(&run, (1, "notes.list"), (HELLO, &answered(body)))
            .await;
        let approval = platform.waits_at(&run, (2, "notes.create"), HELLO).await;
        runs.push((run, approval, body));
    }
    for (run, approval, body) in &runs {
        assert_eq!(platform.approve_run(approval).await.status, 200);
        platform.again(run).await;
        let replayed = platform.ask_call(run, 1, "notes.list").await.json();
        assert_eq!(replayed["answer"]["body"], *body, "{run}");
    }
    let run = running(&platform).await;
    let decided = platform.ask_call(&run, 1, "notes.list").await.json();
    let recorded = platform.record_request(&run, &decided["request"]).await;
    let entry = &recorded.json()["entry_id"];
    let elsewhere = "7a1c3e5f-0000-4000-8000-000000000002";
    let reported = platform
        .report_for(elsewhere, entry, &answered("[3]"))
        .await;
    assert_eq!(reported.status, 404);
    assert_eq!(platform.report(entry, &answered("[3]")).await.status, 201);
}

/// External calls attacks 1, 2 and 3, in part, on `conductor`'s side: an approved write's call
/// with a value other than the approved one, a number written another way, an integer some readers
/// round, a key given twice, a field no fact declares, in another letter case, or a header the
/// platform writes, is refused by the call route and by the record route, sent straight to each;
/// only the approved call leaves.
#[tokio::test]
async fn a_call_whose_facts_are_not_the_approved_ones_in_canonical_form_is_refused_by_both_routes_in_postgres()
 {
    let (platform, _) = curated().await;
    let run = running(&platform).await;
    let approved = r#"{"count":180,"text":"hello"}"#;
    let approval = platform.waits_at(&run, (1, "notes.create"), approved).await;
    assert_eq!(platform.approve_run(&approval).await.status, 200);
    platform.again(&run).await;
    let reordered = r#"{ "text": "hello", "count": 180 }"#;
    let sent = platform
        .ask_with(&run, (1, "notes.create"), reordered)
        .await
        .json();
    assert_eq!(sent["decision"], "send");
    let request = &sent["request"];
    let diverged = [
        r#"{"count":181,"text":"hello"}"#,
        r#"{"count":180,"text":"Hello"}"#,
    ];
    for body in diverged {
        let decided = platform.ask_with(&run, (1, "notes.create"), body).await;
        assert_eq!(decided.json()["reason"], "diverged", "{body}");
        assert_eq!(
            platform.record_body(&run, request, body).await.status,
            409,
            "{body}"
        );
    }
    let malformed = [
        r#"{"count":1.8e2,"text":"hello"}"#,
        r#"{"count":180.0,"text":"hello"}"#,
        r#"{"count":12345678901234567,"text":"hello"}"#,
        r#"{"count":180,"text":"hello","text":"other"}"#,
        r#"{"count":180,"text":"hello","folder":"archive"}"#,
        r#"{"count":180,"Text":"hello"}"#,
        r#"{"count":180,"text":"hello","Authorization":"Bearer stolen"}"#,
        r#"{"count":180,"text":"hello","Idempotency-Key":"again"}"#,
    ];
    for body in malformed {
        let decided = platform.ask_with(&run, (1, "notes.create"), body).await;
        assert_eq!(decided.status, 400, "{body}");
        assert_eq!(
            platform.record_body(&run, request, body).await.status,
            409,
            "{body}"
        );
    }
    assert_eq!(platform.recorded_sequences(&run).await, Vec::<i32>::new());
    let recorded = platform.record_body(&run, request, reordered).await;
    assert_eq!(recorded.status, 201);
    assert_eq!(platform.recorded_sequences(&run).await, [1]);
}

impl Platformed {
    /// A run of `curate` for the person whose platform token is `token`, waiting at its write of
    /// `body`, approved by them, and taken again: the run, and the request its approved call is
    /// let out with.
    async fn approved_as(&self, token: &str, body: &str) -> (String, Value) {
        let accepted = self.tool_call_as(token, "curate").await.json();
        let run = accepted["id"].as_str().unwrap().to_owned();
        self.again(&run).await;
        let decided = self.ask_with(&run, (1, "notes.create"), body).await.json();
        assert_eq!(decided, json!({"decision": "wait"}));
        assert_eq!(self.finish(&run, "waiting").await.status, 204);
        let approval: String =
            sqlx::query_scalar("SELECT approval_id::text FROM step WHERE run_id = $1::uuid")
                .bind(&run)
                .fetch_one(&self.database.admin)
                .await
                .unwrap();
        assert_eq!(self.approve_run_as(token, &approval).await.status, 200);
        self.again(&run).await;
        let decided = self.ask_with(&run, (1, "notes.create"), body).await.json();
        assert_eq!(decided["decision"], "send");
        (run, decided["request"].clone())
    }

    /// Each refused run's call the record kept, oldest first: its run, its person and why.
    async fn refused_calls(&self) -> Vec<(String, String, String)> {
        sqlx::query_as(
            "SELECT run_id::text, person_id::text, outcome FROM record_entry
             WHERE kind = 'external_call.refused' ORDER BY id",
        )
        .fetch_all(&self.database.admin)
        .await
        .unwrap()
    }
}

/// A tool whose approved first write fails before it is sent, and that goes on to a second write,
/// ends its attempt waiting for the second write's approval: the run waits, not queued again by the
/// first write's approval.
#[tokio::test]
async fn a_tool_whose_approved_first_write_fails_and_goes_on_to_a_second_write_waits_for_the_second_in_postgres()
 {
    let (platform, _) = curated().await;
    let run = running(&platform).await;
    let first = platform.waits_at(&run, (1, "notes.create"), HELLO).await;
    assert_eq!(platform.approve_run(&first).await.status, 200);
    platform.again(&run).await;
    let approved = platform.ask_call(&run, 1, "notes.create").await.json();
    assert_eq!(approved["decision"], "send");
    let other = r#"{"text":"other"}"#;
    let second = platform.waits_at(&run, (2, "notes.create"), other).await;
    assert_ne!(second, first);
    assert!(
        platform.hand_out().await.is_none(),
        "a run waiting for its second write was handed out"
    );
    assert_eq!(platform.recorded_sequences(&run).await, Vec::<i32>::new());
}

/// Action record attack 6, in part, for a run's calls: the calls external calls attacks 1, 2 and
/// 3 send straight to the call route and to the record route, a value other than the approved
/// one, the approved value written another way, a field no fact declares and a header the platform
/// writes, are each recorded with the person the run acts for, as is a call over its limits. Past
/// five in an hour, a person's refused call gets the same answer at either route and leaves no
/// entry, and a run that acts for no one records none; nothing leaves.
#[tokio::test]
async fn each_call_refused_at_the_call_or_record_route_is_recorded_with_its_runs_person_up_to_five_an_hour_in_postgres()
 {
    let (platform, _) = curated().await;
    let approved = r#"{"count":180,"text":"hello"}"#;
    let refused = [
        r#"{"count":181,"text":"hello"}"#,
        r#"{"count":1.8e2,"text":"hello"}"#,
        r#"{"count":180,"text":"hello","folder":"archive"}"#,
        r#"{"count":180,"text":"hello","Authorization":"Bearer stolen"}"#,
    ];
    let (mine, my_request) = platform
        .approved_as(&platform.end_user(END_USER).await, approved)
        .await;
    let ask = |body: &'static str| platform.ask_with(&mine, (1, "notes.create"), body);
    let mut answers = Vec::new();
    for body in refused {
        answers.push(ask(body).await);
    }
    let statuses: Vec<u16> = answers.iter().map(|answer| answer.status).collect();
    assert_eq!(statuses, [200, 400, 400, 400]);
    assert_eq!(answers[0].json()["reason"], "diverged");
    let someone = platform.end_user(SOMEONE).await;
    let (theirs, their_request) = platform.approved_as(&someone, approved).await;
    let mut recorded = Vec::new();
    for body in refused {
        recorded.push(platform.record_body(&theirs, &their_request, body).await);
    }
    assert!(recorded.iter().all(|answer| answer.status == 409));
    let over = "n".repeat(130);
    let fifth = platform.ask_with(&mine, (1, &over), approved).await;
    assert_eq!(fifth.status, 400);
    let sixth = ask(refused[1]).await;
    assert_eq!((sixth.status, &sixth.body), (400, &answers[1].body));
    let seventh = platform.record_body(&mine, &my_request, refused[0]).await;
    assert_eq!((seventh.status, &seventh.body), (409, &recorded[0].body));
    let nobody = run(&platform.database, &platform.project, "running").await;
    let nobodys = platform
        .ask_with(nobody.as_str(), (1, "notes.create"), approved)
        .await;
    assert_eq!(nobodys.json()["reason"], "not_used");
    let not_theirs = platform.record_body(nobody.as_str(), &my_request, approved);
    assert_eq!(not_theirs.await.status, 409);
    let (me, them) = (
        platform.person_id(END_USER).await,
        platform.person_id(SOMEONE).await,
    );
    let mut expected: Vec<(String, String, String)> = Vec::new();
    for reason in ["diverged", "not_shortest", "undeclared", "undeclared"] {
        expected.push((mine.clone(), me.clone(), reason.to_owned()));
    }
    for _ in refused {
        expected.push((theirs.clone(), them.clone(), "differs".to_owned()));
    }
    expected.push((mine.clone(), me.clone(), "over_limits".to_owned()));
    assert_eq!(platform.refused_calls().await, expected);
    for each in [&mine, &theirs] {
        assert_eq!(platform.recorded_sequences(each).await, Vec::<i32>::new());
    }
}

/// A report that an attempt waits, refused because the attempt already ended, holds the run's row
/// no longer than its answer: the run, queued again by its approval, is free to take at once, and
/// the hand-out right after the refusal, which skips rows held elsewhere, hands it out.
#[tokio::test]
async fn a_refused_report_lets_go_of_its_run_before_it_is_answered_in_postgres() {
    let (platform, _) = governed().await;
    let run = platform.tool_call("add_note").await.json()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(platform.hand_out().await.unwrap()["run_id"], run.as_str());
    let decided = platform.ask_call(&run, 1, "notes.create").await.json();
    assert_eq!(decided, json!({"decision": "wait"}));
    let approval: String =
        sqlx::query_scalar("SELECT approval_id::text FROM step WHERE run_id = $1::uuid")
            .bind(&run)
            .fetch_one(&platform.database.admin)
            .await
            .unwrap();
    assert_eq!(platform.approve_run(&approval).await.status, 200);
    assert_eq!(platform.finish(&run, "waiting").await.status, 204);
    assert_eq!(platform.finish(&run, "waiting").await.status, 409);
    let free: Option<String> =
        sqlx::query_scalar("SELECT state FROM run WHERE id = $1::uuid FOR UPDATE NOWAIT")
            .bind(&run)
            .fetch_optional(&platform.database.admin)
            .await
            .unwrap();
    assert_eq!(free.as_deref(), Some("queued"));
    assert_eq!(platform.hand_out().await.unwrap()["run_id"], run.as_str());
}
