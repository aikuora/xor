//! What the feed never shows: another operator's project, on any route, nor its events among an
//! operator's own; and, in any event, a request's path, the issuer or subject of a sign-in, or
//! anything the record keeps as content.

use serde_json::{Value, json};

use crate::identity::tests::exchange::END_USER;
use crate::identity::tests::governed::ADMIN;
use crate::identity::tests::modelled::{CLAUDE, answered, call, modelled};
use crate::identity::tests::{ISSUER, Platformed, platformed, project};
use crate::streams::testing::{Sse, open, served};

use super::{STREAM, fed, number, project_of, recorded};

/// Every field an event's `data` may hold.
const DATA: [&str; 27] = [
    "person",
    "asked_by",
    "approved_by",
    "content",
    "operator",
    "run",
    "step",
    "sequence",
    "session",
    "session_step",
    "version",
    "revocation",
    "approval",
    "agent",
    "tool",
    "connector",
    "endpoint",
    "method",
    "provider",
    "model",
    "outcome",
    "refusal",
    "finish",
    "tree_version",
    "node",
    "required",
    "usage",
];
const SECOND_OPERATOR: &str = "second-operator-credential";
/// Someone a trusted provider vouches for who is no project admin.
const STRANGER: &str = "stranger-31";

/// A second operator, with its own credential, and a project of its own with three entries.
async fn second_operator(platform: &Platformed) -> String {
    sqlx::query(
        "INSERT INTO operator_credential (secret_hash) VALUES (sha256(convert_to($1, 'UTF8')))",
    )
    .bind(SECOND_OPERATOR)
    .execute(&platform.database.admin)
    .await
    .unwrap();
    let theirs = project(&platform.router, SECOND_OPERATOR, "rival-notes")
        .await
        .0;
    recorded(&platform.database, &theirs, 2).await;
    theirs
}

#[tokio::test]
async fn another_operators_project_is_not_found_and_its_events_are_never_shown_in_postgres() {
    let platform = platformed().await;
    let theirs = second_operator(&platform).await;
    fed(&platform.database).await;
    let base = served(platform.router.clone()).await;
    let credential = platform.operator.as_str();
    let stream = format!("/v1/projects/{theirs}/events/stream");
    assert_eq!(
        platform.page(credential, Some(&theirs), "").await.status,
        404
    );
    assert_eq!(open(&base, (&stream, credential), None).await.status, 404);
    let mine = platform.events(None).await;
    assert_ne!(mine.len(), 0);
    assert!(
        mine.iter()
            .all(|event| project_of(event) == platform.project)
    );
    let page = platform
        .page(SECOND_OPERATOR, None, "?limit=500")
        .await
        .json();
    let seen = page["events"].as_array().unwrap();
    assert_eq!(seen.len(), 3, "its project's making and its two entries");
    assert!(seen.iter().all(|event| project_of(event) == theirs));
    let own = format!("/v1/projects/{}/events/stream", platform.project);
    for wrong in ["", "not-a-credential"] {
        assert_eq!(platform.page(wrong, None, "").await.status, 401);
        assert_eq!(
            platform
                .page(wrong, Some(&platform.project), "")
                .await
                .status,
            401
        );
        for path in [STREAM, own.as_str()] {
            assert_eq!(open(&base, (path, wrong), None).await.status, 401, "{path}");
        }
    }
}

/// Organization isolation attack: an operator reads another's events through the engine's stream.
/// A stream open for a second operator sends its own project's events and none of the first
/// operator's, which are recorded after it opened and take positions before its own newest.
#[tokio::test]
async fn an_engine_stream_never_sends_another_operators_events_in_postgres() {
    let platform = platformed().await;
    let theirs = second_operator(&platform).await;
    fed(&platform.database).await;
    let base = served(platform.router.clone()).await;
    let mut stream = Sse::open(&base, (STREAM, SECOND_OPERATOR), None).await;
    for _ in 0..3 {
        let frame = stream.frame().await;
        assert_eq!(project_of(&frame.data), theirs);
    }
    recorded(&platform.database, &platform.project, 2).await;
    recorded(&platform.database, &theirs, 1).await;
    fed(&platform.database).await;
    let page = platform
        .page(SECOND_OPERATOR, None, "?limit=500")
        .await
        .json();
    let newest = page["events"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(project_of(&newest), theirs);
    let frame = stream.frame().await;
    assert_eq!(project_of(&frame.data), theirs);
    assert_eq!(number(&frame.data, "position"), number(&newest, "position"));
}

/// A project's life that leaves paths, content, issuers and subjects in its record: an approved
/// run that writes a note, a model call answered with its usage, a sign-in refused, and an end
/// user's read of an approval that is not there.
async fn lived(platform: &Platformed, governing: &str) {
    assert_eq!(platform.enter(governing, "notes").await.status, 200);
    platform.ran_to_its_end().await;
    let step = "t1/a1/1";
    let recorded = platform
        .model_call(&call(&platform.project, step, "assistant", CLAUDE))
        .await;
    assert_eq!(recorded.status, 201);
    let entry = recorded.json()["entry_id"].as_i64().unwrap();
    let usage = json!({"input_tokens": 40, "output_tokens": 9});
    let outcome = platform
        .outcome(entry, &answered(&platform.project, &usage))
        .await;
    assert_eq!(outcome.status, 201);
    let refused = platform.sign_in(ISSUER, STRANGER, None).await;
    assert_eq!(refused.back("reason").as_deref(), Some("not-admin"));
    let token = platform.end_user(END_USER).await;
    let missing = "7a1c3e5f-0000-4000-8000-0000000000ee";
    assert_eq!(platform.read_approval_as(&token, missing).await.status, 404);
}

/// Organization isolation attack 24: an operator reads content or personal data through the
/// events. No event carries a request's path, a sign-in's issuer or subject, or anything the record
/// keeps as content; `data` holds only the fields its schema names, and its schema refuses any
/// other.
#[tokio::test]
async fn no_event_of_the_feed_carries_content_or_personal_data_in_postgres() {
    let (platform, governing, _turns) = modelled().await;
    lived(&platform, &governing).await;
    fed(&platform.database).await;
    let events = platform.events(None).await;
    let kinds: Vec<&str> = events
        .iter()
        .map(|event| event["type"].as_str().unwrap())
        .collect();
    for kind in [
        "xor.external_call.recorded",
        "xor.model_call.answered",
        "xor.sign_in.refused",
    ] {
        assert!(kinds.contains(&kind), "{kind} in {kinds:?}");
    }
    let text = Value::Array(events.clone()).to_string();
    // Every content long enough not to be found by chance in any text.
    let contents: Vec<String> =
        sqlx::query_scalar("SELECT body FROM record_content WHERE length(body) >= 4")
            .fetch_all(&platform.database.admin)
            .await
            .unwrap();
    assert_ne!(contents.len(), 0);
    let issuers: Vec<String> =
        sqlx::query_scalar("SELECT issuer FROM record_entry WHERE issuer IS NOT NULL")
            .fetch_all(&platform.database.admin)
            .await
            .unwrap();
    assert_ne!(issuers.len(), 0);
    let kept = ["/notes", ISSUER, STRANGER, ADMIN, END_USER];
    for sought in contents
        .iter()
        .map(String::as_str)
        .chain(kept)
        .chain(issuers.iter().map(String::as_str))
    {
        assert!(!text.contains(sought), "an event holds {sought}");
    }
    for event in &events {
        for name in event["data"].as_object().unwrap().keys() {
            assert!(DATA.contains(&name.as_str()), "data.{name}");
        }
    }
    let contract: Value = serde_json::from_str(
        &std::fs::read_to_string(schema::contracts().join(super::EVENTS)).unwrap(),
    )
    .unwrap();
    let data = &contract["components"]["schemas"]["EventData"];
    assert_eq!(data["additionalProperties"], false);
    let declared: Vec<&String> = data["properties"].as_object().unwrap().keys().collect();
    assert_eq!(declared.len(), DATA.len());
}
