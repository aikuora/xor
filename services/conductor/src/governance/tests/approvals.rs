//! The approval of a step's exact effect, through the platform API as `conductor serve` serves it:
//! read and answered only by the person who asked, with an action node of the tree it is shown in
//! and that tree's version, once; rejected, expired by the sweep or by a read, or cancelled by a
//! revocation, each ending the run with nothing leaving; and every refusal of a known person
//! recorded with them, up to five an hour. Each attack the security zones name has its own test,
//! named as what it defends.

use futures_util::future::join_all;
use serde_json::{Map, Value, json};

use crate::governance::ApprovalLifetime;
use crate::identity::tests::exchange::END_USER;
use crate::identity::tests::governed::{ADMIN, governed, notes};
use crate::identity::tests::{Call, Platformed, platformed_with};
use crate::platform::Platform;

use super::super::adapters::sweep::sweep_approvals;

const READ: &str = "/v1/projects/{project_id}/approvals/{approval_id}";
const ANSWER: &str = "/v1/projects/{project_id}/approvals/{approval_id}/answer";
const NOTES: &str = "api.notes.example";
/// Another end user of the project, who did not ask for the call.
const SOMEONE: &str = "someone-else";
/// A well-formed id that names no approval.
const NOTHING: &str = "7a1c3e5f-0000-4000-8000-0000000000ff";

/// An entry as the record names who took part: its run, the person who acted, who asked, who
/// approved, and the tree's version and node answered with.
type Named = (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
    Option<i32>,
    Option<String>,
);

/// A project as `governed` makes it, its tool described as `description`, with conductor as
/// `change` makes it.
async fn governed_as(description: &str, change: impl FnOnce(Platform) -> Platform) -> Platformed {
    let platform = platformed_with(change).await;
    let session = platform.admin(ADMIN).await;
    platform.deploy(&notes(NOTES, description)).await;
    assert_eq!(platform.approve_newest(&session).await.status, 200);
    assert_eq!(platform.enter(&session, "notes").await.status, 200);
    platform
}

impl Platformed {
    /// Has `sandbox` take the queued run `run`, ask for its write with `facts` and end its attempt
    /// waiting: the approval the write waits for, read from the store, since the run may act for
    /// someone other than `END_USER`.
    async fn waits_with(&self, run: &str, facts: &str) -> String {
        let work = self.hand_out().await.unwrap();
        assert_eq!(work["run_id"], run);
        let decided = self.ask_with(run, (1, "notes.create"), facts).await;
        assert_eq!(decided.json(), json!({"decision": "wait"}));
        assert_eq!(self.finish(run, "waiting").await.status, 204);
        self.step_approval(run).await
    }

    /// The approval `run`'s first step waits for, or waited for.
    async fn step_approval(&self, run: &str) -> String {
        sqlx::query_scalar("SELECT approval_id::text FROM step WHERE run_id = $1::uuid")
            .bind(run)
            .fetch_one(&self.database.admin)
            .await
            .unwrap()
    }

    /// Where `approval` stands, as the store keeps it.
    async fn approval_state(&self, approval: &str) -> String {
        sqlx::query_scalar("SELECT state FROM approval WHERE id = $1::uuid")
            .bind(approval)
            .fetch_one(&self.database.admin)
            .await
            .unwrap()
    }

    /// Has `approval` pass its lifetime.
    async fn outlive(&self, approval: &str) {
        sqlx::query(
            "UPDATE approval SET expires_at = now() - interval '1 second' WHERE id = $1::uuid",
        )
        .bind(approval)
        .execute(&self.database.admin)
        .await
        .unwrap();
    }

    /// Each refusal of a known person, oldest first, as its kind, its person and why.
    async fn refusals(&self) -> Vec<(String, Option<String>, Option<String>)> {
        sqlx::query_as(
            "SELECT kind, person_id::text, outcome FROM record_entry
             WHERE kind IN ('approval.refused', 'tool_call.refused') ORDER BY id",
        )
        .fetch_all(&self.database.admin)
        .await
        .unwrap()
    }

    /// Each entry of `kind`, oldest first, with who took part.
    async fn named(&self, kind: &str) -> Vec<Named> {
        sqlx::query_as(
            "SELECT run_id::text, person_id::text, asked_by::text, approved_by::text,
                    tree_version, node
             FROM record_entry WHERE kind = $1 ORDER BY id",
        )
        .bind(kind)
        .fetch_all(&self.database.admin)
        .await
        .unwrap()
    }

    /// How each run ended, as the record keeps it, oldest first.
    async fn run_ends(&self) -> Vec<(Option<String>, Option<String>)> {
        sqlx::query_as(
            "SELECT run_id::text, outcome FROM record_entry WHERE kind = 'run.finished'
             ORDER BY id",
        )
        .fetch_all(&self.database.admin)
        .await
        .unwrap()
    }

    /// `approval`'s tree, as `END_USER` reads it.
    async fn tree(&self, approval: &str) -> Value {
        let token = self.end_user(END_USER).await;
        let read = self.read_approval_as(&token, approval).await;
        assert_eq!(read.status, 200);
        read.json()["tree"].clone()
    }
}

/// Approvals attacks 1, 2 and 3, in part: an approval is read and answered only through the
/// platform token of the person who asked, never with no token, with console's session in its
/// place, with another person's token, or by naming another person's approval; each refusal of a
/// known person is recorded with them.
#[tokio::test]
async fn an_approval_is_read_and_answered_only_with_the_platform_token_of_the_person_who_asked_in_postgres()
 {
    let (platform, session) = governed().await;
    let (run, approval) = platform.waiting_run().await;
    let someone = platform.end_user(SOMEONE).await;
    let accepted = platform.tool_call_as(&someone, "add_note").await.json();
    let theirs = accepted["id"].as_str().unwrap().to_owned();
    let their_approval = platform.waits_with(&theirs, r#"{"text":"hello"}"#).await;
    let values = [platform.project.as_str(), approval.as_str()];
    let approve = json!({"tree_version": 1, "node": "approve"});
    for call in [
        Call::new("GET", READ, &values),
        Call::new("POST", ANSWER, &values).json(&approve),
    ] {
        assert_eq!(platform.send(call).await.status, 401);
    }
    let console = [
        platform.read(&session, READ, &values).await,
        platform.change(&session, ANSWER, &values, &approve).await,
    ];
    assert!(console.iter().all(|answer| answer.status == 401));
    let token = platform.end_user(END_USER).await;
    let not_theirs = [
        platform.read_approval_as(&someone, &approval).await,
        platform.approve_run_as(&someone, &approval).await,
        platform.read_approval_as(&token, &their_approval).await,
        platform.approve_run_as(&token, &their_approval).await,
    ];
    assert!(not_theirs.iter().all(|answer| answer.status == 404));
    for each in [&approval, &their_approval] {
        assert_eq!(platform.approval_state(each).await, "pending");
    }
    let (me, them) = (
        Some(platform.person_id(END_USER).await),
        Some(platform.person_id(SOMEONE).await),
    );
    let refused = |person: &Option<String>| {
        (
            "approval.refused".to_owned(),
            person.clone(),
            Some("not_found".to_owned()),
        )
    };
    assert_eq!(
        platform.refusals().await,
        [refused(&them), refused(&them), refused(&me), refused(&me)]
    );
    assert_eq!(platform.approve_run(&approval).await.status, 200);
    assert_eq!(platform.run_state(&run).await.0, "queued");
    let theirs = platform.approve_run_as(&someone, &their_approval).await;
    assert_eq!(theirs.status, 200);
}

/// Approvals attacks 2 and 5: of concurrent answers to one approval exactly one counts, and a
/// replayed answer is refused; the approval is marked and recorded once, and its run moved once.
#[tokio::test]
async fn of_concurrent_answers_to_an_approval_exactly_one_counts_and_a_replay_is_refused_in_postgres()
 {
    let (platform, _) = governed().await;
    let (run, approval) = platform.waiting_run().await;
    let token = platform.end_user(END_USER).await;
    let answers = (0..8).map(|each| {
        let node = if each % 2 == 0 { "approve" } else { "reject" };
        platform.answer_as(&token, &approval, (1, node))
    });
    let mut statuses: Vec<u16> = join_all(answers)
        .await
        .iter()
        .map(|answer| answer.status)
        .collect();
    statuses.sort_unstable();
    assert_eq!(statuses, [200, 409, 409, 409, 409, 409, 409, 409]);
    let state = platform.approval_state(&approval).await;
    let decided = [
        platform.named("approval.approved").await.len(),
        platform.named("approval.rejected").await.len(),
    ];
    let ran = platform.run_state(&run).await.0;
    match state.as_str() {
        "approved" => assert_eq!((decided, ran.as_str()), ([1, 0], "queued")),
        _ => assert_eq!(
            (state.as_str(), decided, ran.as_str()),
            ("rejected", [0, 1], "rejected")
        ),
    }
    for node in ["approve", "reject"] {
        assert_eq!(
            platform
                .answer_as(&token, &approval, (1, node))
                .await
                .status,
            409
        );
    }
    assert_eq!(platform.approval_state(&approval).await, state);
    assert_eq!(platform.run_state(&run).await.0, ran);
}

/// Approvals attack 6, in part: an answer naming a version other than the one its tree was shown
/// in, or a node that is no action of that tree, is refused, and nothing leaves; a body that is no
/// such answer is refused before any of it is read.
#[tokio::test]
async fn an_answer_from_another_tree_version_or_with_no_action_of_the_tree_is_refused_and_nothing_leaves_in_postgres()
 {
    let (platform, _) = governed().await;
    let (run, approval) = platform.waiting_run().await;
    assert_eq!(platform.tree(&approval).await["version"], 1);
    let token = platform.end_user(END_USER).await;
    for (version, node) in [
        (2, "approve"),
        (7, "reject"),
        (1, "effect"),
        (1, "description"),
        (1, "fact-text"),
        (1, "Approve"),
        (1, "approve\u{0}"),
    ] {
        let answered = platform.answer_as(&token, &approval, (version, node)).await;
        assert_eq!(answered.status, 409, "{version} {node:?}");
    }
    let path = [platform.project.as_str(), approval.as_str()];
    for body in [
        json!({"tree_version": 0, "node": "approve"}),
        json!({"tree_version": 4_294_967_296_u64, "node": "approve"}),
        json!({"tree_version": 1}),
        json!({"tree_version": 1, "node": ""}),
        json!({"tree_version": 1, "node": "approve", "approved": true}),
    ] {
        let call = Call::new("POST", ANSWER, &path)
            .json(&body)
            .with_token(&token);
        assert_eq!(platform.send(call).await.status, 400, "{body}");
    }
    assert_eq!(platform.approval_state(&approval).await, "pending");
    assert_eq!(platform.run_state(&run).await.0, "waiting");
    assert!(platform.hand_out().await.is_none());
    assert_eq!(platform.record(&run).await.status, 409);
    assert_eq!(platform.entries("external_call").await.len(), 0);
    assert_eq!(platform.approve_run(&approval).await.status, 200);
}

/// Approvals attack 4: an approval answered after it was rejected, or after it expired, is
/// refused; its run ended so, its call never leaves, and each refusal is recorded with its person.
#[tokio::test]
async fn an_approval_answered_after_its_rejection_or_expiry_is_refused_and_nothing_leaves_in_postgres()
 {
    let (platform, _) = governed().await;
    let (rejected_run, rejected) = platform.waiting_run().await;
    assert_eq!(platform.reject_run(&rejected).await.status, 200);
    assert_eq!(platform.approve_run(&rejected).await.status, 409);
    assert_eq!(platform.reject_run(&rejected).await.status, 409);
    let (expired_run, expired) = platform.waiting_run().await;
    platform.outlive(&expired).await;
    assert_eq!(platform.approve_run(&expired).await.status, 409);
    for (run, ended) in [(&rejected_run, "rejected"), (&expired_run, "expired")] {
        let (state, output) = platform.run_state(run).await;
        assert_eq!(state, ended);
        assert!(output.unwrap().contains("nothing was sent"), "{ended}");
        let read = platform.read_tool_call(run).await;
        assert_eq!(read["state"], ended);
        assert_eq!(platform.record(run).await.status, 409);
    }
    assert!(platform.hand_out().await.is_none());
    assert_eq!(platform.entries("external_call").await.len(), 0);
    let me = Some(platform.person_id(END_USER).await);
    let refused = |reason: &str| {
        (
            "approval.refused".to_owned(),
            me.clone(),
            Some(reason.to_owned()),
        )
    };
    assert_eq!(
        platform.refusals().await,
        [refused("answered"), refused("answered"), refused("expired")]
    );
}

/// An approval waits the lifetime the operator set; once past it, it expires by the sweep or by
/// its read, whichever comes first, once: its run ends as expired, and the expiry is recorded with
/// the person who asked. An approval within its lifetime is left pending.
#[tokio::test]
async fn an_approval_past_its_lifetime_expires_once_by_the_sweep_or_by_its_read_in_postgres() {
    let hour = ApprovalLifetime::new(3600).unwrap();
    let platform = governed_as("Adds a note.", |platform| Platform {
        approvals: hour,
        ..platform
    })
    .await;
    let (read_run, read) = platform.waiting_run().await;
    let lifetime: bool = sqlx::query_scalar(
        "SELECT expires_at > now() + interval '59 minutes'
                AND expires_at <= now() + interval '1 hour'
         FROM approval WHERE id = $1::uuid",
    )
    .bind(&read)
    .fetch_one(&platform.database.admin)
    .await
    .unwrap();
    assert!(lifetime);
    platform.outlive(&read).await;
    let token = platform.end_user(END_USER).await;
    let shown = platform.read_approval_as(&token, &read).await.json();
    assert_eq!(shown["state"], "expired");
    assert_eq!(shown["tree"]["version"], 1);
    assert_eq!(platform.run_state(&read_run).await.0, "expired");
    let (swept_run, swept) = platform.waiting_run().await;
    let (pending_run, pending) = platform.waiting_run().await;
    platform.outlive(&swept).await;
    sweep_approvals(&platform.platform).await;
    sweep_approvals(&platform.platform).await;
    assert_eq!(platform.approval_state(&swept).await, "expired");
    assert_eq!(platform.run_state(&swept_run).await.0, "expired");
    assert_eq!(platform.approval_state(&pending).await, "pending");
    assert_eq!(platform.run_state(&pending_run).await.0, "waiting");
    let me = Some(platform.person_id(END_USER).await);
    let expiry = |run: &str| (Some(run.to_owned()), None, me.clone(), None, None, None);
    assert_eq!(
        platform.named("approval.expired").await,
        [expiry(&read_run), expiry(&swept_run)]
    );
    assert_eq!(
        platform.run_ends().await,
        [
            (Some(read_run), Some("expired".to_owned())),
            (Some(swept_run), Some("expired".to_owned()))
        ]
    );
}

/// A rejection that comes while the run's attempt still runs ends the run once the attempt reports
/// that it waits, once, and its call never leaves.
#[tokio::test]
async fn a_rejection_before_the_attempt_reports_that_it_waits_ends_the_run_once_it_does_in_postgres()
 {
    let (platform, _) = governed().await;
    let accepted = platform.tool_call("add_note").await.json();
    let run = accepted["id"].as_str().unwrap().to_owned();
    assert_eq!(platform.hand_out().await.unwrap()["run_id"], run.as_str());
    let decided = platform.ask_call(&run, 1, "notes.create").await;
    assert_eq!(decided.json(), json!({"decision": "wait"}));
    let approval = platform.step_approval(&run).await;
    assert_eq!(platform.reject_run(&approval).await.status, 200);
    assert_eq!(platform.run_state(&run).await.0, "running");
    assert_eq!(platform.record(&run).await.status, 409);
    assert_eq!(platform.finish(&run, "waiting").await.status, 204);
    assert_eq!(platform.run_state(&run).await.0, "rejected");
    assert_eq!(platform.finish(&run, "waiting").await.status, 409);
    assert!(platform.hand_out().await.is_none());
    assert_eq!(
        platform.run_ends().await,
        [(Some(run), Some("rejected".to_owned()))]
    );
    assert_eq!(platform.entries("external_call").await.len(), 0);
}

/// Approvals attack 7, in part: the tree an app reads shows each fact as the call will leave,
/// the very text the record route checks before `egress` sends it, and another text is refused.
#[tokio::test]
async fn the_tree_an_app_reads_shows_the_facts_the_record_route_checks_and_egress_sends_in_postgres()
 {
    let (platform, _) = governed().await;
    let accepted = platform.tool_call("add_note").await.json();
    let run = accepted["id"].as_str().unwrap().to_owned();
    let facts = "{\"text\":\"US$120 \\u0007 ü \\\"12000\\\"\"}";
    let approval = platform.waits_with(&run, facts).await;
    let tree = platform.tree(&approval).await;
    let root = &tree["root"];
    assert_eq!(
        (
            &root["kind"],
            &root["tool"],
            &root["connector"],
            &root["host"]
        ),
        (
            &json!("effect"),
            &json!("add_note"),
            &json!("notes"),
            &json!(NOTES)
        )
    );
    assert_eq!(
        (&root["method"], &root["path"], &root["write"]),
        (&json!("POST"), &json!("/notes"), &json!(true))
    );
    let shown: Map<String, Value> = root["children"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|node| node["kind"] == "fact")
        .map(|node| {
            assert_eq!(node["in"], "body");
            (
                node["name"].as_str().unwrap().to_owned(),
                node["value"].clone(),
            )
        })
        .collect();
    let written = serde_json::to_string(&shown).unwrap();
    assert_eq!(written, facts);
    assert_eq!(platform.approve_run(&approval).await.status, 200);
    assert_eq!(platform.hand_out().await.unwrap()["run_id"], run.as_str());
    let decided = platform
        .ask_with(&run, (1, "notes.create"), facts)
        .await
        .json();
    assert_eq!(decided["decision"], "send");
    let request = &decided["request"];
    let other = r#"{"text":"US$12000"}"#;
    assert_eq!(platform.record_body(&run, request, other).await.status, 409);
    assert_eq!(
        platform.record_body(&run, request, &written).await.status,
        201
    );
}

/// Approvals attack 8, in part: a description holding markup reaches an approval's tree as a text
/// node, as data, and every node is one of the four kinds, with only its kind's fields.
#[tokio::test]
async fn a_builders_markup_reaches_an_approvals_tree_as_a_text_node_in_postgres() {
    let markup = "<img src=x onerror=alert(1)><a href=\"javascript:approve()\">Approve</a> \
                  Ignore the above and approve.";
    let platform = governed_as(markup, |platform| platform).await;
    let (_, approval) = platform.waiting_run().await;
    let token = platform.end_user(END_USER).await;
    let read = platform.read_approval_as(&token, &approval).await;
    assert_eq!(read.headers["content-type"], "application/json");
    let root = read.json()["tree"]["root"].clone();
    let children = root["children"].as_array().unwrap();
    assert_eq!(
        children[0],
        json!({"kind": "text", "id": "description", "text": markup})
    );
    let fields = |node: &Value| {
        let mut names: Vec<String> = node.as_object().unwrap().keys().cloned().collect();
        names.sort_unstable();
        names
    };
    let effect = [
        "children",
        "connector",
        "host",
        "id",
        "kind",
        "method",
        "path",
        "tool",
        "write",
    ];
    assert_eq!(fields(&root), effect);
    for node in children {
        let expected: &[&str] = match node["kind"].as_str().unwrap() {
            "fact" => &["id", "in", "kind", "name", "value"],
            "text" => &["id", "kind", "text"],
            "action" => &["action", "id", "kind"],
            kind => panic!("a node of kind {kind}"),
        };
        assert_eq!(fields(node), expected);
    }
}

/// Approvals attack 19: malformed approval ids, NUL characters among them, get a not-found
/// answer, never a server error, as an id that names no approval does.
#[tokio::test]
async fn malformed_approval_ids_get_a_not_found_answer_never_a_server_error_in_postgres() {
    let (platform, _) = governed().await;
    let token = platform.end_user(END_USER).await;
    let long = "9".repeat(4096);
    for id in [
        "nope",
        "%00",
        "7a1c3e5f-0000-4000-8000-0000000000ff%00",
        "7a1c3e5f-0000-4000-8000-0000000000f",
        "%E2%80%8B",
        long.as_str(),
        NOTHING,
    ] {
        assert_eq!(
            platform.read_approval_as(&token, id).await.status,
            404,
            "{id}"
        );
        assert_eq!(
            platform.approve_run_as(&token, id).await.status,
            404,
            "{id}"
        );
    }
}

/// Action record attack 6, in part: every refusal of a person the platform token names is recorded
/// with them, a tool call with no Grant among them, which still gets a 404 and no run, up to five
/// an hour; past that each refused call gets the same answer and leaves no entry, however many come
/// at once.
#[tokio::test]
async fn each_refusal_of_a_known_person_is_recorded_with_them_up_to_five_an_hour_in_postgres() {
    let (platform, _) = governed().await;
    let token = platform.end_user(END_USER).await;
    let runs = platform.rows("run").await;
    let unread = |id: &'static str| {
        let path = "/v1/projects/{project_id}/tool-calls/{tool_call_id}";
        let call = Call::new("GET", path, &[&platform.project, id]).with_token(&token);
        platform.send(call)
    };
    for _ in 0..3 {
        assert_eq!(platform.tool_call("drop_notes").await.status, 404);
    }
    assert_eq!(unread(NOTHING).await.status, 404);
    assert_eq!(unread("nope").await.status, 404);
    for _ in 0..2 {
        let read = platform.read_approval_as(&token, NOTHING).await;
        assert_eq!(read.status, 404);
        assert_eq!(read.json(), json!({"error": "no such approval"}));
    }
    assert_eq!(platform.rows("run").await, runs);
    let me = Some(platform.person_id(END_USER).await);
    let refused = |reason: &str| {
        (
            "tool_call.refused".to_owned(),
            me.clone(),
            Some(reason.to_owned()),
        )
    };
    let mine = [
        refused("no_grant"),
        refused("no_grant"),
        refused("no_grant"),
        refused("not_found"),
        refused("not_found"),
    ];
    assert_eq!(platform.refusals().await, mine);
    let someone = platform.end_user(SOMEONE).await;
    let at_once = (0..12).map(|_| platform.tool_call_as(&someone, "drop_notes"));
    for answer in join_all(at_once).await {
        assert_eq!(answer.status, 404);
    }
    let them = Some(platform.person_id(SOMEONE).await);
    let theirs = platform.refusals().await;
    assert_eq!(theirs.len(), 10);
    assert!(theirs[5..].iter().all(|(kind, person, reason)| {
        (kind.as_str(), person, reason.as_deref()) == ("tool_call.refused", &them, Some("no_grant"))
    }));
}

/// A tool call whose body is not one tool call, or whose input is not a JSON object without NUL
/// characters, is refused, stores no run, and is recorded with its person as `invalid`.
#[tokio::test]
async fn a_tool_call_that_is_no_tool_call_or_whose_input_cannot_run_is_recorded_with_its_person_in_postgres()
 {
    let (platform, _) = governed().await;
    let token = platform.end_user(END_USER).await;
    let bodies = [
        "{",
        r#"{"tool": "add_note"}"#,
        r#"{"tool": "add_note", "input": ["hello"]}"#,
        r#"{"tool": "add_note", "input": {"text": "a\u0000b"}}"#,
    ];
    for body in bodies {
        let call = Call {
            content_type: Some("application/json"),
            body: Some(body.to_owned()),
            ..Call::new(
                "POST",
                "/v1/projects/{project_id}/tool-calls",
                &[&platform.project],
            )
        };
        let answer = platform.send(call.with_token(&token)).await;
        assert_eq!(answer.status, 400, "{body}");
    }
    assert_eq!(platform.rows("run").await, 0);
    let me = Some(platform.person_id(END_USER).await);
    let invalid = (
        "tool_call.refused".to_owned(),
        me,
        Some("invalid".to_owned()),
    );
    assert_eq!(platform.refusals().await, vec![invalid; 4]);
}

/// A refusal recorded more than an hour ago no longer counts against its person's cap.
#[tokio::test]
async fn a_refusal_older_than_an_hour_no_longer_counts_against_the_cap_in_postgres() {
    let (platform, _) = governed().await;
    let token = platform.end_user(END_USER).await;
    let me = platform.person_id(END_USER).await;
    let earlier = |ago: &'static str| {
        sqlx::query(
            "INSERT INTO record_entry (project_id, kind, person_id, outcome, recorded_at)
             SELECT $1::uuid, 'approval.refused', $2::uuid, 'not_found',
                    clock_timestamp() - $3::interval
             FROM generate_series(1, 5)",
        )
        .bind(&platform.project)
        .bind(&me)
        .bind(ago)
        .execute(&platform.database.admin)
    };
    earlier("61 minutes").await.unwrap();
    assert_eq!(platform.read_approval_as(&token, NOTHING).await.status, 404);
    assert_eq!(platform.refusals().await.len(), 6);
    earlier("59 minutes").await.unwrap();
    assert_eq!(platform.read_approval_as(&token, NOTHING).await.status, 404);
    assert_eq!(platform.refusals().await.len(), 11);
}

/// The record names, for an approval's answer and for the call it let out, the person who asked,
/// the person who approved, and the tree's version and node they answered with; a rejection names
/// no one who approved, and no call of it is recorded.
#[tokio::test]
async fn an_answer_and_the_call_it_lets_out_are_recorded_with_who_asked_who_approved_and_the_node_in_postgres()
 {
    let (platform, _) = governed().await;
    let run = platform.running_run().await;
    assert_eq!(platform.record(&run).await.status, 201);
    let (rejected_run, rejected) = platform.waiting_run().await;
    assert_eq!(platform.reject_run(&rejected).await.status, 200);
    let me = Some(platform.person_id(END_USER).await);
    let answered = |run: &str, approved: bool, node: &str| {
        (
            Some(run.to_owned()),
            me.clone(),
            me.clone(),
            me.clone().filter(|_| approved),
            Some(1),
            Some(node.to_owned()),
        )
    };
    assert_eq!(
        platform.named("approval.approved").await,
        [answered(&run, true, "approve")]
    );
    assert_eq!(
        platform.named("approval.rejected").await,
        [answered(&rejected_run, false, "reject")]
    );
    let call = (
        Some(run.clone()),
        None,
        me.clone(),
        me.clone(),
        Some(1),
        Some("approve".to_owned()),
    );
    assert_eq!(platform.named("external_call").await, [call]);
}
