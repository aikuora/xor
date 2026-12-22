//! Sessions and their messages through the platform API: opened only with an agent of the newest
//! version, each message kept once by its id, the events read after a sequence, each session its
//! person's alone, and each refusal recorded with the token's person.

use serde_json::json;

use crate::identity::tests::Call;
use crate::identity::tests::exchange::END_USER;

use super::{EVENTS, agents_platform, new_id, says};

#[tokio::test]
async fn a_session_opens_only_with_an_agent_of_the_newest_version_in_postgres() {
    let agents = agents_platform().await;
    assert_eq!(agents.open("nobody").await.status, 404);
    assert_eq!(agents.open(&"a".repeat(65)).await.status, 404);
    let session = agents.session().await;
    let read = agents.read(&session).await;
    assert_eq!(
        read,
        json!({"id": session, "agent": "assistant", "state": "idle", "last_seq": 0})
    );
}

#[tokio::test]
async fn a_message_sent_again_gets_its_first_sequence_and_a_new_one_during_a_turn_conflicts_in_postgres()
 {
    let agents = agents_platform().await;
    let session = agents.session().await;
    let id = new_id(&agents.platformed).await;
    let first = agents.message(&session, &id, "Add a note.").await;
    assert_eq!(first.status, 202);
    assert_eq!(first.json(), json!({"seq": 1}));
    assert_eq!(agents.read(&session).await["state"], "working");
    let again = agents.message(&session, &id, "Another text.").await;
    assert_eq!((again.status, again.json()), (202, json!({"seq": 1})));
    let other = new_id(&agents.platformed).await;
    assert_eq!(agents.message(&session, &other, "More.").await.status, 409);
    for (id, text) in [
        ("not-an-id".to_owned(), "Hi.".to_owned()),
        (other.clone(), "a".repeat(32 * 1024 + 1)),
        (other.clone(), "a\0b".to_owned()),
    ] {
        assert_eq!(agents.message(&session, &id, &text).await.status, 400);
    }
    agents.script([says("Noted.")]);
    agents.take().await;
    assert_eq!(
        agents.message(&session, &id, "Again.").await.json(),
        json!({"seq": 1})
    );
    assert_eq!(agents.say(&session, "Next.").await, 4);
    let missing = new_id(&agents.platformed).await;
    assert_eq!(agents.message(&missing, &other, "Hi.").await.status, 404);
}

#[tokio::test]
async fn events_are_read_after_a_sequence_within_their_limits_in_postgres() {
    let agents = agents_platform().await;
    let session = agents.session().await;
    agents.say(&session, "Hello.").await;
    agents.script([says("Hi.")]);
    agents.take().await;
    let page = agents.events_page(&session, "?after=1&limit=1").await;
    assert_eq!(page.status, 200);
    let events = page.json()["events"].clone();
    assert_eq!(events.as_array().unwrap().len(), 1);
    assert_eq!(events[0]["seq"], 2);
    assert_eq!(events[0]["turn"], 1);
    assert_eq!(
        events[0]["event"],
        json!({"type": "answer", "text": "Hi.", "finish": "stop"})
    );
    for query in ["?limit=0", "?limit=501", "?after=-1", "?limit=x"] {
        assert_eq!(
            agents.events_page(&session, query).await.status,
            400,
            "{query}"
        );
    }
    let seqs: Vec<i64> = agents
        .events(&session)
        .await
        .iter()
        .map(|event| event["seq"].as_i64().unwrap())
        .collect();
    assert_eq!(seqs, [1, 2, 3]);
}

#[tokio::test]
async fn a_session_is_read_continued_and_followed_only_by_the_person_who_opened_it_in_postgres() {
    let agents = agents_platform().await;
    let session = agents.session().await;
    agents.say(&session, "Mine.").await;
    let platformed = &agents.platformed;
    let someone = platformed.end_user("someone-else").await;
    assert_eq!(agents.read_as(&someone, &session).await.status, 404);
    let id = new_id(platformed).await;
    let sent = agents
        .message_as(&someone, &session, (&id, "Theirs."))
        .await;
    assert_eq!(sent.status, 404);
    let events = Call::new("GET", EVENTS, &[agents.project(), &session]).with_token(&someone);
    assert_eq!(platformed.send(events).await.status, 404);
    let stream = "/v1/projects/{project_id}/sessions/{session_id}/stream";
    let call = Call::new("GET", stream, &[agents.project(), &session]).with_token(&someone);
    assert_eq!(platformed.send(call).await.status, 404);
    let theirs = agents.open_as(&someone, "assistant").await;
    assert_eq!(theirs.status, 201);
    let theirs = theirs.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(agents.read_as(&someone, &theirs).await.status, 200);
    assert_eq!(
        agents.read_as(&agents.token().await, &theirs).await.status,
        404
    );
    assert_eq!(agents.kinds(&session).await, ["message"]);
    let people: (String, String) = sqlx::query_as(
        "SELECT session.person_id::text, person.id::text FROM session
         JOIN person ON person.project_id = session.project_id AND person.subject = $2
         WHERE session.id = $1::uuid",
    )
    .bind(&session)
    .bind(crate::identity::tests::exchange::END_USER)
    .fetch_one(&platformed.database.admin)
    .await
    .unwrap();
    assert_eq!(people.0, people.1);
}

/// Action record attack 6, in part: each refusal of a session's route is recorded with the
/// token's person and why, up to five an hour, past which the refused request gets the same answer
/// and leaves no entry.
#[tokio::test]
async fn each_refusal_of_a_sessions_route_is_recorded_with_its_person_in_postgres() {
    let agents = agents_platform().await;
    let session = agents.session().await;
    let platformed = &agents.platformed;
    let someone = platformed.end_user("someone-else").await;
    assert_eq!(agents.read_as(&someone, &session).await.status, 404);
    let events = Call::new("GET", EVENTS, &[agents.project(), &session]).with_token(&someone);
    assert_eq!(platformed.send(events).await.status, 404);
    let stream = "/v1/projects/{project_id}/sessions/{session_id}/stream";
    let call = Call::new("GET", stream, &[agents.project(), &session]).with_token(&someone);
    assert_eq!(platformed.send(call).await.status, 404);
    assert_eq!(agents.open_as(&someone, "nobody").await.status, 404);
    let id = new_id(platformed).await;
    let sent = agents
        .message_as(&someone, &session, (&id, "Theirs."))
        .await;
    assert_eq!(sent.status, 404);
    assert_eq!(agents.read_as(&someone, "nope").await.status, 404);
    let page = agents.events_page(&session, "?limit=0").await;
    assert_eq!(page.status, 400);
    let first = new_id(platformed).await;
    assert_eq!(agents.message(&session, &first, "Go.").await.status, 202);
    let other = new_id(platformed).await;
    assert_eq!(agents.message(&session, &other, "More.").await.status, 409);
    let recorded: Vec<(Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT person_id::text, outcome FROM record_entry WHERE kind = 'session.refused'
         ORDER BY id",
    )
    .fetch_all(&platformed.database.admin)
    .await
    .unwrap();
    let them = Some(platformed.person_id("someone-else").await);
    let me = Some(
        platformed
            .person_id(crate::identity::tests::exchange::END_USER)
            .await,
    );
    let entry = |person: &Option<String>, reason: &str| (person.clone(), Some(reason.to_owned()));
    assert_eq!(
        recorded,
        [
            entry(&them, "not_found"),
            entry(&them, "not_found"),
            entry(&them, "not_found"),
            entry(&them, "no_agent"),
            entry(&them, "not_found"),
            entry(&me, "invalid"),
            entry(&me, "busy"),
        ]
    );
}

/// An opening or a message whose body is not one such request is refused, and recorded with the
/// token's person as `invalid`, as the session's other refusals are.
#[tokio::test]
async fn a_body_that_is_not_one_such_request_is_recorded_with_its_person_in_postgres() {
    let agents = agents_platform().await;
    let session = agents.session().await;
    let token = agents.token().await;
    let platformed = &agents.platformed;
    let opening = "/v1/projects/{project_id}/sessions";
    let messages = "/v1/projects/{project_id}/sessions/{session_id}/messages";
    let sent = [
        (opening, "{"),
        (opening, r#"{"agent": 1}"#),
        (messages, "{"),
        (
            messages,
            r#"{"id": "4f8c2a1e-6b3d-4e5f-8a7b-9c0d1e2f3a4b"}"#,
        ),
    ];
    for (path, body) in sent {
        let call = Call {
            content_type: Some("application/json"),
            body: Some(body.to_owned()),
            ..Call::new("POST", path, &[agents.project(), &session])
        };
        let answer = platformed.send(call.with_token(&token)).await;
        assert_eq!(answer.status, 400, "{path} {body}");
    }
    let recorded: Vec<(Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT person_id::text, outcome FROM record_entry WHERE kind = 'session.refused'",
    )
    .fetch_all(&platformed.database.admin)
    .await
    .unwrap();
    let me = Some(platformed.person_id(END_USER).await);
    assert_eq!(recorded, vec![(me, Some("invalid".to_owned())); 4]);
    assert_eq!(agents.read(&session).await["last_seq"], 0);
}

#[tokio::test]
async fn a_session_made_before_sessions_had_people_is_no_ones_in_postgres() {
    let agents = agents_platform().await;
    let session = agents.session().await;
    agents
        .admin_sql("UPDATE session SET person_id = NULL")
        .await;
    assert_eq!(
        agents.read_as(&agents.token().await, &session).await.status,
        404
    );
}
